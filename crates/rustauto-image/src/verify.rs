//! Read-only post-build verification APIs for [`FlashImage`].
//!
//! Complements [`FlashImage::apply_crc_blocks`], [`FlashImage::apply_hash_blocks`],
//! and [`FlashImage::apply_sign_blocks`] by auditing existing ELF32, Intel HEX,
//! Motorola S-Record, or raw binary flash images without mutating them.
//!
//! External signature verifiers are invoked directly via [`std::process::Command`]
//! without ever spawning a shell (`sh -c`), matching [`crate::signer`].

use crate::sha256::{SHA256_LEN, format_digest_hex, sha256};
use crate::{
    AddressRange, CrcBlockConfig, CrcEndianness, CrcProfile, CrcTarget, DEFAULT_MAX_BIN_BYTES,
    ElfSource, FlashImage, HashAlgo, HashBlockConfig, SignHandoff, SignInputMode,
    format_target_label, parse_hex_bytes, resolve_symbols_across_elfs,
};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Maximum number of bytes read from a sidecar SHA-256 digest file.
///
/// Valid sidecar files are either 32 raw binary bytes or a 64-character ASCII hex
/// digest (optionally followed by whitespace and a filename). Capping reads prevents
/// unbounded memory allocation on malformed or non-digest inputs.
const MAX_SIDECAR_DIGEST_BYTES: u64 = 4096;

/// Verification outcome for a single CRC-32 or CRC-16 block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcVerifyResult {
    pub profile: CrcProfile,
    pub endianness: CrcEndianness,
    pub range: AddressRange,
    pub target_addr: u32,
    pub expected: u32,
    pub actual: u32,
    pub expected_bytes: Vec<u8>,
    pub actual_bytes: Vec<u8>,
    pub passed: bool,
    pub detail: Option<String>,
}

/// Verification outcome for a single cryptographic hash block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashVerifyResult {
    pub algo: HashAlgo,
    pub range: AddressRange,
    pub target_addr: Option<u32>,
    pub out_path: Option<PathBuf>,
    pub expected: [u8; SHA256_LEN],
    pub actual_embedded: Option<[u8; SHA256_LEN]>,
    pub actual_sidecar: Option<[u8; SHA256_LEN]>,
    pub passed: bool,
    pub detail: Option<String>,
}

/// Configuration for verifying a single external signature block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifySignBlockConfig {
    /// Address window `[start, end)` covered by the signature.
    pub range: AddressRange,
    /// Target address or ELF symbol where the stored signature bytes reside.
    pub target: CrcTarget,
    /// Executable path or name invoked directly via `Command::new`.
    pub cmd: String,
    /// Arguments passed directly to the verifier executable (never through a shell).
    pub args: Vec<String>,
    /// Exact expected stored signature length in bytes.
    pub sig_len: usize,
    /// Whether the verifier receives the 32-byte SHA-256 digest or the raw range bytes.
    pub input_mode: SignInputMode,
    /// Whether payload transfer uses `stdin` or private temp files.
    pub handoff: SignHandoff,
    /// Fill byte substituted for unpopulated gaps inside `range`.
    pub fill_byte: u8,
}

/// Verification outcome for a single external signature block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignVerifyResult {
    pub cmd: String,
    pub input_mode: SignInputMode,
    pub handoff: SignHandoff,
    pub range: AddressRange,
    pub target_addr: u32,
    pub sig_len: usize,
    pub digest: [u8; SHA256_LEN],
    pub signature_sha256: [u8; SHA256_LEN],
    pub exit_code: Option<i32>,
    pub passed: bool,
    pub detail: Option<String>,
}

/// Decode a 2-byte or 4-byte checksum slice under `profile` and `endianness`.
fn decode_checksum(profile: CrcProfile, endianness: CrcEndianness, bytes: &[u8]) -> u32 {
    match profile {
        CrcProfile::Crc32(_) => {
            let arr: [u8; 4] = [bytes[0], bytes[1], bytes[2], bytes[3]];
            match endianness {
                CrcEndianness::Little => u32::from_le_bytes(arr),
                CrcEndianness::Big => u32::from_be_bytes(arr),
            }
        }
        CrcProfile::Crc16(_) => {
            let arr: [u8; 2] = [bytes[0], bytes[1]];
            let v = match endianness {
                CrcEndianness::Little => u16::from_le_bytes(arr),
                CrcEndianness::Big => u16::from_be_bytes(arr),
            };
            u32::from(v)
        }
    }
}

/// Read a sidecar SHA-256 file in either raw 32-byte binary format (emitted by
/// `rustauto-image --hash ...,out=...`) or 64-character ASCII hex text format.
fn read_sidecar_sha256(path: &Path) -> Result<[u8; SHA256_LEN], String> {
    let file = fs::File::open(path)
        .map_err(|e| format!("failed to read sidecar digest {}: {e}", path.display()))?;
    let mut raw = Vec::new();
    file.take(MAX_SIDECAR_DIGEST_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|e| format!("failed to read sidecar digest {}: {e}", path.display()))?;
    if raw.len() as u64 > MAX_SIDECAR_DIGEST_BYTES {
        return Err(format!(
            "sidecar digest {} exceeds maximum size ({MAX_SIDECAR_DIGEST_BYTES} bytes)",
            path.display()
        ));
    }
    if raw.len() == SHA256_LEN {
        let mut out = [0u8; SHA256_LEN];
        out.copy_from_slice(&raw);
        return Ok(out);
    }
    if let Ok(text) = std::str::from_utf8(&raw) {
        let first_token = text.split_whitespace().next().unwrap_or("");
        if let Ok(parsed) = parse_hex_bytes(first_token)
            && parsed.len() == SHA256_LEN
        {
            let mut out = [0u8; SHA256_LEN];
            out.copy_from_slice(&parsed);
            return Ok(out);
        }
    }
    Err(format!(
        "sidecar digest {} has invalid size/format ({} bytes; expected 32 raw bytes or 64 hex chars)",
        path.display(),
        raw.len()
    ))
}

/// Verify one or more CRC-32 or CRC-16 blocks on `image` without mutating it.
pub fn verify_crc_blocks(
    image: &FlashImage,
    elf_sources: &[ElfSource<'_>],
    blocks: &[CrcBlockConfig],
) -> Result<Vec<CrcVerifyResult>, String> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let mut unique_symbols: Vec<&str> = Vec::new();
    let mut seen_symbols: HashSet<&str> = HashSet::new();
    for block in blocks {
        if let CrcTarget::Symbol(sym) = &block.target
            && seen_symbols.insert(sym.as_str())
        {
            unique_symbols.push(sym.as_str());
        }
    }
    let resolved_symbols = resolve_symbols_across_elfs(elf_sources, &unique_symbols, "CRC")?;

    let mut resolved_targets: Vec<(u32, AddressRange)> = Vec::with_capacity(blocks.len());
    let mut total_crc_bytes: u64 = 0;
    for block in blocks {
        let range_len = block.range.len();
        if range_len > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "CRC range 0x{:08x}..0x{:08x} spans {range_len} bytes (limit: {DEFAULT_MAX_BIN_BYTES} bytes)",
                block.range.start, block.range.end
            ));
        }
        total_crc_bytes = total_crc_bytes.checked_add(range_len).ok_or_else(|| {
            format!(
                "cumulative CRC range size overflows u64 (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
            )
        })?;
        if total_crc_bytes > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "cumulative CRC range size ({total_crc_bytes} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
            ));
        }

        let width = block.profile.width_bytes() as u64;
        let target_addr =
            image.resolve_target_addr_for_verify(&block.target, &resolved_symbols, width, "CRC")?;
        let target_end = u64::from(target_addr) + width;
        if target_end > 0x1_0000_0000 {
            return Err(format!(
                "CRC target address 0x{target_addr:08x} ({width} bytes) overflows 32-bit address space"
            ));
        }
        let target_label = format_target_label(&block.target, target_addr, target_end);
        let target_range = AddressRange::new(target_addr, target_end)?;
        if block.range.overlaps(target_range) {
            return Err(format!(
                "CRC target {target_label} overlaps CRC input range 0x{:08x}..0x{:08x}",
                block.range.start, block.range.end
            ));
        }
        resolved_targets.push((target_addr, target_range));
    }

    let mut results = Vec::with_capacity(blocks.len());
    for (block, (target_addr, target_range)) in blocks.iter().zip(resolved_targets) {
        let expected = image.compute_crc_range(block.range, block.profile, block.fill_byte);
        let expected_bytes = block.profile.encode_checksum(expected, block.endianness);
        let actual_bytes = image.read_range(target_range, block.fill_byte)?;
        let actual = decode_checksum(block.profile, block.endianness, &actual_bytes);
        let populated = image.is_range_populated(target_range);

        let (passed, detail) = if !populated {
            (
                false,
                Some(format!(
                    "stored CRC bytes at 0x{:08x}..0x{:08x} are not populated in image",
                    target_range.start, target_range.end
                )),
            )
        } else if actual_bytes != expected_bytes {
            (
                false,
                Some(format!(
                    "CRC mismatch at 0x{target_addr:08x}: expected {}, actual {}",
                    block.profile.format_checksum(expected),
                    block.profile.format_checksum(actual)
                )),
            )
        } else {
            (true, None)
        };

        results.push(CrcVerifyResult {
            profile: block.profile,
            endianness: block.endianness,
            range: block.range,
            target_addr,
            expected,
            actual,
            expected_bytes,
            actual_bytes,
            passed,
            detail,
        });
    }

    Ok(results)
}

/// Verify one or more SHA-256 hash blocks against embedded bytes and/or sidecar files.
pub fn verify_hash_blocks(
    image: &FlashImage,
    elf_sources: &[ElfSource<'_>],
    blocks: &[HashBlockConfig],
) -> Result<Vec<HashVerifyResult>, String> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let mut unique_symbols: Vec<&str> = Vec::new();
    let mut seen_symbols: HashSet<&str> = HashSet::new();
    for block in blocks {
        if let Some(CrcTarget::Symbol(sym)) = &block.target
            && seen_symbols.insert(sym.as_str())
        {
            unique_symbols.push(sym.as_str());
        }
    }
    let resolved_symbols = resolve_symbols_across_elfs(elf_sources, &unique_symbols, "hash")?;

    let mut resolved_targets: Vec<Option<(u32, AddressRange)>> = Vec::with_capacity(blocks.len());
    let mut total_hash_bytes: u64 = 0;
    for block in blocks {
        let range_len = block.range.len();
        if range_len > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "hash range size {range_len} bytes exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)"
            ));
        }
        total_hash_bytes = total_hash_bytes
            .checked_add(range_len)
            .ok_or_else(|| "cumulative hash range size overflows u64".to_string())?;
        if total_hash_bytes > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "cumulative hash range size {total_hash_bytes} bytes exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)"
            ));
        }
        if block.target.is_none() && block.out_path.is_none() {
            return Err(
                "hash verification block requires at least one target (addr, symbol, or out)"
                    .to_string(),
            );
        }
        if let Some(target) = &block.target {
            let width = block.algo.digest_len() as u64;
            let target_addr =
                image.resolve_target_addr_for_verify(target, &resolved_symbols, width, "hash")?;
            let target_end = u64::from(target_addr) + width;
            if target_end > 0x1_0000_0000 {
                return Err(format!(
                    "hash target address 0x{target_addr:08x} ({width} bytes) overflows 32-bit address space"
                ));
            }
            let target_label = format_target_label(target, target_addr, target_end);
            let target_range = AddressRange::new(target_addr, target_end)?;
            if block.range.overlaps(target_range) {
                return Err(format!(
                    "hash target {target_label} overlaps hash input range 0x{:08x}..0x{:08x}",
                    block.range.start, block.range.end
                ));
            }
            resolved_targets.push(Some((target_addr, target_range)));
        } else {
            resolved_targets.push(None);
        }
    }

    let mut results = Vec::with_capacity(blocks.len());
    for (block, resolved) in blocks.iter().zip(resolved_targets) {
        let expected = match block.algo {
            HashAlgo::Sha256 => image.compute_sha256_range(block.range, block.fill_byte),
        };
        let mut errors: Vec<String> = Vec::new();
        let mut actual_embedded: Option<[u8; SHA256_LEN]> = None;
        let mut target_addr: Option<u32> = None;

        if let Some((addr, target_range)) = resolved {
            target_addr = Some(addr);
            let stored = image.read_range(target_range, block.fill_byte)?;
            let mut arr = [0u8; SHA256_LEN];
            arr.copy_from_slice(&stored);
            actual_embedded = Some(arr);

            if !image.is_range_populated(target_range) {
                errors.push(format!(
                    "embedded digest at 0x{:08x}..0x{:08x} is not populated in image",
                    target_range.start, target_range.end
                ));
            } else if arr != expected {
                errors.push(format!(
                    "embedded digest mismatch at 0x{addr:08x}: expected {}, actual {}",
                    format_digest_hex(&expected),
                    format_digest_hex(&arr)
                ));
            }
        }

        let mut actual_sidecar: Option<[u8; SHA256_LEN]> = None;
        if let Some(ref out_path) = block.out_path {
            match read_sidecar_sha256(out_path) {
                Ok(sidecar) => {
                    actual_sidecar = Some(sidecar);
                    if sidecar != expected {
                        errors.push(format!(
                            "sidecar digest mismatch in {}: expected {}, actual {}",
                            out_path.display(),
                            format_digest_hex(&expected),
                            format_digest_hex(&sidecar)
                        ));
                    }
                }
                Err(msg) => errors.push(msg),
            }
        }

        let passed = errors.is_empty();
        let detail = if passed {
            None
        } else {
            Some(errors.join("; "))
        };

        results.push(HashVerifyResult {
            algo: block.algo,
            range: block.range,
            target_addr,
            out_path: block.out_path.clone(),
            expected,
            actual_embedded,
            actual_sidecar,
            passed,
            detail,
        });
    }

    Ok(results)
}

/// Verify one or more external signature blocks by invoking each configured verifier
/// directly via [`std::process::Command`] without a shell.
pub fn verify_sign_blocks(
    image: &FlashImage,
    elf_sources: &[ElfSource<'_>],
    blocks: &[VerifySignBlockConfig],
) -> Result<Vec<SignVerifyResult>, String> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let mut unique_symbols: Vec<&str> = Vec::new();
    let mut seen_symbols: HashSet<&str> = HashSet::new();
    for block in blocks {
        if let CrcTarget::Symbol(sym) = &block.target
            && seen_symbols.insert(sym.as_str())
        {
            unique_symbols.push(sym.as_str());
        }
    }
    let resolved_symbols = resolve_symbols_across_elfs(elf_sources, &unique_symbols, "signature")?;

    let mut resolved_targets: Vec<(u32, AddressRange)> = Vec::with_capacity(blocks.len());
    let mut total_sign_bytes: u64 = 0;
    for block in blocks {
        let range_len = block.range.len();
        if range_len > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "signature range size {range_len} bytes exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)"
            ));
        }
        total_sign_bytes = total_sign_bytes
            .checked_add(range_len)
            .ok_or_else(|| "cumulative signature range size overflows u64".to_string())?;
        if total_sign_bytes > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "cumulative signature range size {total_sign_bytes} bytes exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)"
            ));
        }
        if block.cmd.trim().is_empty() {
            return Err("signature verifier command must not be empty".to_string());
        }
        if block.sig_len == 0 {
            return Err("signature verifier expected length (sig_len) must be > 0".to_string());
        }
        if block.sig_len as u64 > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "signature length {} exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)",
                block.sig_len
            ));
        }
        let width = block.sig_len as u64;
        let target_addr = image.resolve_target_addr_for_verify(
            &block.target,
            &resolved_symbols,
            width,
            "signature",
        )?;
        let target_end = u64::from(target_addr) + width;
        if target_end > 0x1_0000_0000 {
            return Err(format!(
                "signature target 0x{target_addr:08x} ({} bytes) overflows 32-bit address space",
                block.sig_len
            ));
        }
        let target_label = format_target_label(&block.target, target_addr, target_end);
        let target_range = AddressRange::new(target_addr, target_end)?;
        if block.range.overlaps(target_range) {
            return Err(format!(
                "signature target {target_label} overlaps signed input range 0x{:08x}..0x{:08x}",
                block.range.start, block.range.end
            ));
        }
        resolved_targets.push((target_addr, target_range));
    }

    let mut results = Vec::with_capacity(blocks.len());
    for (block, (target_addr, target_range)) in blocks.iter().zip(resolved_targets) {
        let digest = image.compute_sha256_range(block.range, block.fill_byte);
        let sig_bytes = image.read_range(target_range, block.fill_byte)?;
        let signature_sha256 = sha256(&sig_bytes);

        if !image.is_range_populated(target_range) {
            results.push(SignVerifyResult {
                cmd: block.cmd.clone(),
                input_mode: block.input_mode,
                handoff: block.handoff,
                range: block.range,
                target_addr,
                sig_len: block.sig_len,
                digest,
                signature_sha256,
                exit_code: None,
                passed: false,
                detail: Some(format!(
                    "stored signature bytes at 0x{:08x}..0x{:08x} are not populated in image",
                    target_range.start, target_range.end
                )),
            });
            continue;
        }

        let raw_buf: Vec<u8>;
        let payload: &[u8] = match block.input_mode {
            SignInputMode::Digest => &digest,
            SignInputMode::Raw => {
                raw_buf = image.read_range(block.range, block.fill_byte)?;
                &raw_buf
            }
        };

        let (passed, exit_code, detail) =
            invoke_external_verifier(block, target_addr, &digest, payload, &sig_bytes)?;

        results.push(SignVerifyResult {
            cmd: block.cmd.clone(),
            input_mode: block.input_mode,
            handoff: block.handoff,
            range: block.range,
            target_addr,
            sig_len: block.sig_len,
            digest,
            signature_sha256,
            exit_code,
            passed,
            detail,
        });
    }

    Ok(results)
}

fn invoke_external_verifier(
    cfg: &VerifySignBlockConfig,
    target_addr: u32,
    digest: &[u8; SHA256_LEN],
    payload: &[u8],
    sig_bytes: &[u8],
) -> Result<(bool, Option<i32>, Option<String>), String> {
    let range_str = format!("0x{:08x}..0x{:08x}", cfg.range.start, cfg.range.end);
    let target_str = format!("0x{target_addr:08x}");
    let sig_len_str = cfg.sig_len.to_string();
    let digest_hex = format_digest_hex(digest);

    let tmp_dir = PrivateTempDir::new("rustauto-image-verify")
        .map_err(|e| format!("failed to create private temp directory for verifier: {e}"))?;
    let sig_path = tmp_dir.path().join("signature.bin");
    fs::write(&sig_path, sig_bytes).map_err(|e| {
        format!(
            "failed to write verifier signature file {}: {e}",
            sig_path.display()
        )
    })?;
    let sig_str = sig_path.to_string_lossy().into_owned();

    let output = match cfg.handoff {
        SignHandoff::Stdin => {
            let expanded_args: Vec<String> = cfg
                .args
                .iter()
                .map(|arg| {
                    arg.replace("{signature}", &sig_str)
                        .replace("{sig}", &sig_str)
                })
                .collect();

            let mut command = Command::new(&cfg.cmd);
            command
                .args(&expanded_args)
                .env("RUSTAUTO_VERIFY_MODE", cfg.input_mode.as_str())
                .env("RUSTAUTO_VERIFY_RANGE", &range_str)
                .env("RUSTAUTO_VERIFY_TARGET", &target_str)
                .env("RUSTAUTO_VERIFY_SIG_LEN", &sig_len_str)
                .env("RUSTAUTO_VERIFY_DIGEST_HEX", &digest_hex)
                .env("RUSTAUTO_VERIFY_SIG", &sig_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = command
                .spawn()
                .map_err(|e| format!("failed to spawn external verifier '{}': {e}", cfg.cmd))?;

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
                    Err(std::io::Error::other(
                        "verifier stdin writer thread panicked",
                    ))
                });
                (wres, out)
            });

            let output = output_res
                .map_err(|e| format!("failed waiting for external verifier '{}': {e}", cfg.cmd))?;
            if let Err(e) = write_res {
                return Err(format!(
                    "failed to write payload to external verifier '{}': {e}",
                    cfg.cmd
                ));
            }
            output
        }
        SignHandoff::File => {
            let in_path = tmp_dir.path().join("payload.bin");
            fs::write(&in_path, payload).map_err(|e| {
                format!(
                    "failed to write verifier input file {}: {e}",
                    in_path.display()
                )
            })?;
            let in_str = in_path.to_string_lossy().into_owned();
            let expanded_args: Vec<String> = cfg
                .args
                .iter()
                .map(|arg| {
                    arg.replace("{input}", &in_str)
                        .replace("{signature}", &sig_str)
                        .replace("{sig}", &sig_str)
                })
                .collect();

            Command::new(&cfg.cmd)
                .args(&expanded_args)
                .env("RUSTAUTO_VERIFY_MODE", cfg.input_mode.as_str())
                .env("RUSTAUTO_VERIFY_RANGE", &range_str)
                .env("RUSTAUTO_VERIFY_TARGET", &target_str)
                .env("RUSTAUTO_VERIFY_SIG_LEN", &sig_len_str)
                .env("RUSTAUTO_VERIFY_DIGEST_HEX", &digest_hex)
                .env("RUSTAUTO_VERIFY_INPUT", &in_path)
                .env("RUSTAUTO_VERIFY_SIG", &sig_path)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("failed to execute external verifier '{}': {e}", cfg.cmd))?
        }
    };

    if output.status.success() {
        return Ok((true, Some(0), None));
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr_trimmed = stderr.trim();
    let code_desc = match output.status.code() {
        Some(code) => format!("exit status {code}"),
        None => "terminated by signal".to_string(),
    };
    let detail = if stderr_trimmed.is_empty() {
        format!("external verifier '{}' failed with {code_desc}", cfg.cmd)
    } else {
        format!(
            "external verifier '{}' failed with {code_desc}: {stderr_trimmed}",
            cfg.cmd
        )
    };
    Ok((false, output.status.code(), Some(detail)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Crc16Profile, Crc32Profile, Region};

    fn make_base_image() -> FlashImage {
        FlashImage::from_regions(
            0,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: (0u8..64).collect(),
            }],
        )
        .unwrap()
    }

    #[test]
    fn verifies_crc32_and_crc16_pass_and_detects_bit_flips() {
        let mut img = make_base_image();
        let blocks = vec![
            CrcBlockConfig {
                range: AddressRange::new(0x8000_0000, 0x8000_0040).unwrap(),
                target: CrcTarget::Address(0x8000_0040),
                profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                endianness: CrcEndianness::Little,
                fill_byte: 0xFF,
            },
            CrcBlockConfig {
                range: AddressRange::new(0x8000_0000, 0x8000_0040).unwrap(),
                target: CrcTarget::Address(0x8000_0044),
                profile: CrcProfile::Crc16(Crc16Profile::Ccitt),
                endianness: CrcEndianness::Big,
                fill_byte: 0xFF,
            },
        ];
        img.apply_crc_blocks(&[], &blocks, None).unwrap();

        let ok_res = img.verify_crc_blocks(&[], &blocks).unwrap();
        assert_eq!(ok_res.len(), 2);
        assert!(ok_res.iter().all(|r| r.passed));

        // Flip a single byte in the covered payload.
        let mut corrupted = img.clone();
        corrupted.write_bytes(0x8000_0010, &[0xFF]).unwrap();
        let bad_res = corrupted.verify_crc_blocks(&[], &blocks).unwrap();
        assert!(bad_res.iter().all(|r| !r.passed));
        assert_ne!(bad_res[0].expected, bad_res[0].actual);
        assert_ne!(bad_res[1].expected, bad_res[1].actual);

        // Flip a single byte in the stored CRC-32 only.
        let mut bad_crc = img.clone();
        let orig = bad_crc
            .read_range(AddressRange::new(0x8000_0040, 0x8000_0041).unwrap(), 0)
            .unwrap();
        bad_crc.write_bytes(0x8000_0040, &[orig[0] ^ 0x01]).unwrap();
        let mixed = bad_crc.verify_crc_blocks(&[], &blocks).unwrap();
        assert!(!mixed[0].passed);
        assert!(mixed[1].passed);
    }

    #[test]
    fn verifies_sha256_embedded_and_sidecar_binary_and_hex() {
        let mut img = make_base_image();
        let td = PrivateTempDir::new("rustauto-image-verify-hash").unwrap();
        let bin_sidecar = td.path().join("app.sha256");
        let hex_sidecar = td.path().join("app.sha256.txt");

        let block = HashBlockConfig {
            algo: HashAlgo::Sha256,
            range: AddressRange::new(0x8000_0000, 0x8000_0040).unwrap(),
            target: Some(CrcTarget::Address(0x8000_0080)),
            out_path: Some(bin_sidecar.clone()),
            fill_byte: 0xFF,
        };
        let applied = img
            .apply_hash_blocks(&[], std::slice::from_ref(&block), &[], None)
            .unwrap();
        fs::write(&bin_sidecar, applied[0].digest).unwrap();
        fs::write(
            &hex_sidecar,
            format!("{}  app.hex\n", format_digest_hex(&applied[0].digest)),
        )
        .unwrap();

        let res_bin = img
            .verify_hash_blocks(&[], std::slice::from_ref(&block))
            .unwrap();
        assert!(res_bin[0].passed);
        assert_eq!(res_bin[0].actual_embedded, Some(applied[0].digest));
        assert_eq!(res_bin[0].actual_sidecar, Some(applied[0].digest));

        let hex_block = HashBlockConfig {
            out_path: Some(hex_sidecar),
            ..block.clone()
        };
        let res_hex = img.verify_hash_blocks(&[], &[hex_block]).unwrap();
        assert!(res_hex[0].passed);

        // Corrupt a payload byte -> both embedded and sidecar mismatch.
        let mut bad = img.clone();
        bad.write_bytes(0x8000_0000, &[0x99]).unwrap();
        let res_bad = bad.verify_hash_blocks(&[], &[block]).unwrap();
        assert!(!res_bad[0].passed);
        assert!(
            res_bad[0]
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("mismatch")
        );
    }

    #[test]
    fn verifies_external_signature_via_stdin_and_file_without_shell() {
        let mut img = make_base_image();
        let range = AddressRange::new(0x8000_0000, 0x8000_0040).unwrap();
        let digest = img.compute_sha256_range(range, 0xFF);
        // Store the 32-byte digest itself as a synthetic 32-byte signature at 0x8000_0080.
        img.write_bytes(0x8000_0080, &digest).unwrap();

        let td = PrivateTempDir::new("rustauto-image-verify-sign").unwrap();
        let script = td.path().join("verify_sig.py");
        fs::write(
            &script,
            r#"import os, sys
mode = sys.argv[1]
if mode == 'stdin':
    payload = sys.stdin.buffer.read()
    sig = open(os.environ['RUSTAUTO_VERIFY_SIG'], 'rb').read()
else:
    payload = open(sys.argv[2], 'rb').read()
    sig = open(sys.argv[3], 'rb').read()
if payload != sig:
    sys.stderr.write('signature mismatch\n')
    sys.exit(1)
sys.exit(0)
"#,
        )
        .unwrap();

        let stdin_cfg = VerifySignBlockConfig {
            range,
            target: CrcTarget::Address(0x8000_0080),
            cmd: "python3".to_string(),
            args: vec![script.display().to_string(), "stdin".to_string()],
            sig_len: SHA256_LEN,
            input_mode: SignInputMode::Digest,
            handoff: SignHandoff::Stdin,
            fill_byte: 0xFF,
        };
        let file_cfg = VerifySignBlockConfig {
            range,
            target: CrcTarget::Address(0x8000_0080),
            cmd: "python3".to_string(),
            args: vec![
                script.display().to_string(),
                "file".to_string(),
                "{input}".to_string(),
                "{signature}".to_string(),
            ],
            sig_len: SHA256_LEN,
            input_mode: SignInputMode::Digest,
            handoff: SignHandoff::File,
            fill_byte: 0xFF,
        };

        let ok = img
            .verify_sign_blocks(&[], &[stdin_cfg.clone(), file_cfg.clone()])
            .unwrap();
        assert_eq!(ok.len(), 2);
        assert!(ok[0].passed);
        assert_eq!(ok[0].exit_code, Some(0));
        assert!(ok[1].passed);
        assert_eq!(ok[1].exit_code, Some(0));

        // Flip a signature byte -> verifier returns exit 1.
        let mut bad = img.clone();
        bad.write_bytes(0x8000_0080, &[digest[0] ^ 0xFF]).unwrap();
        let fail = bad.verify_sign_blocks(&[], &[stdin_cfg, file_cfg]).unwrap();
        assert!(!fail[0].passed);
        assert_eq!(fail[0].exit_code, Some(1));
        assert!(
            fail[0]
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("signature mismatch")
        );
        assert!(!fail[1].passed);
        assert_eq!(fail[1].exit_code, Some(1));
    }

    #[test]
    fn rejects_oversized_verify_ranges() {
        let img = make_base_image();
        let huge = AddressRange::new(0x8000_0000, 0xFFFF_0000).unwrap();
        let err = img
            .verify_crc_blocks(
                &[],
                &[CrcBlockConfig {
                    range: huge,
                    target: CrcTarget::Address(0x0000_0000),
                    profile: CrcProfile::default(),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
            )
            .unwrap_err();
        assert!(err.contains("limit:"), "{err}");
    }

    #[test]
    fn rejects_oversized_sidecar_sha256_file() {
        let td = PrivateTempDir::new("rustauto-image-sidecar-cap").unwrap();
        let big_sidecar = td.path().join("huge.sha256");
        fs::write(
            &big_sidecar,
            vec![b'a'; (MAX_SIDECAR_DIGEST_BYTES + 128) as usize],
        )
        .unwrap();
        let err = read_sidecar_sha256(&big_sidecar).unwrap_err();
        assert!(err.contains("exceeds maximum size"), "{err}");
    }

    #[test]
    fn verify_sign_handles_large_signature_without_e2big() {
        // 200 KiB signature would exceed Linux MAX_ARG_STRLEN (128 KiB) if hex-encoded in env.
        let sig_len = 200 * 1024;
        let payload_len = 64u32;
        let sig_bytes = vec![0xA5u8; sig_len];
        let img = FlashImage::from_regions(
            0,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: (0u8..64).collect(),
                },
                Region {
                    start: 0x8001_0000,
                    data: sig_bytes,
                },
            ],
        )
        .unwrap();

        let td = PrivateTempDir::new("rustauto-image-large-sig").unwrap();
        let script = td.path().join("check_large_sig.py");
        fs::write(
            &script,
            r#"import os, sys
assert 'RUSTAUTO_VERIFY_SIG_HEX' not in os.environ
sig = open(os.environ['RUSTAUTO_VERIFY_SIG'], 'rb').read()
if len(sig) != int(os.environ['RUSTAUTO_VERIFY_SIG_LEN']):
    sys.exit(1)
sys.exit(0)
"#,
        )
        .unwrap();

        let cfg = VerifySignBlockConfig {
            range: AddressRange::new(0x8000_0000, 0x8000_0000 + u64::from(payload_len)).unwrap(),
            target: CrcTarget::Address(0x8001_0000),
            cmd: "python3".to_string(),
            args: vec![script.display().to_string()],
            sig_len,
            input_mode: SignInputMode::Digest,
            handoff: SignHandoff::Stdin,
            fill_byte: 0xFF,
        };
        let results = img.verify_sign_blocks(&[], &[cfg]).unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].passed, "{:?}", results[0]);
    }

    #[test]
    fn unpopulated_symbol_targets_report_structured_failures_instead_of_write_span_error() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SymbolSpec};
        use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_ALLOC, SHF_EXECINSTR, STB_GLOBAL};

        // Sidecar ELF defines loadable symbols at 0x8000_0040..0x8000_0084 inside a 160-byte PT_LOAD,
        // while the flash image under verification only populates 0x8000_0000..0x8000_0040.
        let elf_payload = vec![0xFFu8; 160];
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &elf_payload));
        let text_idx = b.add_text_section(
            ".text",
            0x8000_0000,
            SHF_ALLOC | SHF_EXECINSTR,
            &elf_payload,
        );
        for (name, addr, size) in [
            ("__crc_slot", 0x8000_0040u32, 4u32),
            ("__hash_slot", 0x8000_0044u32, 32u32),
            ("__sig_slot", 0x8000_0064u32, 32u32),
        ] {
            b.add_symbol(SymbolSpec {
                name: name.to_string(),
                st_value: addr,
                st_size: size,
                st_info: (STB_GLOBAL << 4) | 1,
                st_other: 0,
                st_shndx: text_idx,
            });
        }
        let elf_bytes = b.build();
        let elf_sources = [ElfSource {
            source: "app.elf",
            bytes: &elf_bytes,
        }];

        let img = make_base_image();
        let range = AddressRange::new(0x8000_0000, 0x8000_0040).unwrap();

        let crc_res = img
            .verify_crc_blocks(
                &elf_sources,
                &[CrcBlockConfig {
                    range,
                    target: CrcTarget::Symbol("__crc_slot".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
            )
            .expect("verify_crc_blocks should return structured failure, not Err");
        assert_eq!(crc_res.len(), 1);
        assert!(!crc_res[0].passed);
        assert!(
            crc_res[0]
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("not populated"),
            "{:?}",
            crc_res[0]
        );

        let hash_res = img
            .verify_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range,
                    target: Some(CrcTarget::Symbol("__hash_slot".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
            )
            .expect("verify_hash_blocks should return structured failure, not Err");
        assert_eq!(hash_res.len(), 1);
        assert!(!hash_res[0].passed);
        assert!(
            hash_res[0]
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("not populated"),
            "{:?}",
            hash_res[0]
        );

        let sign_res = img
            .verify_sign_blocks(
                &elf_sources,
                &[VerifySignBlockConfig {
                    range,
                    target: CrcTarget::Symbol("__sig_slot".to_string()),
                    cmd: "python3".to_string(),
                    args: vec![],
                    sig_len: SHA256_LEN,
                    input_mode: SignInputMode::Digest,
                    handoff: SignHandoff::Stdin,
                    fill_byte: 0xFF,
                }],
            )
            .expect("verify_sign_blocks should return structured failure, not Err");
        assert_eq!(sign_res.len(), 1);
        assert!(!sign_res[0].passed);
        assert!(
            sign_res[0]
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("not populated"),
            "{:?}",
            sign_res[0]
        );
    }
}
