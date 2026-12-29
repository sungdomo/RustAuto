//! HTTPS mirror download client, proxy/CA configuration, and credential store
//! for `rustauto-up` (zero external crate dependencies).
//!
//! Credentials are stored exclusively in `${RUSTAUTO_HOME}/credentials.toml`
//! (never in `rustauto.toml`) and passed to `curl` via stdin (`--config -`) so
//! bearer tokens never appear in process arguments, stdout, or stderr.

use crate::ed25519::{TrustedPublicKey, parse_detached_signature, verify_with_keyring};
use crate::json::parse_json;
use crate::sha256::sha256_file_nofollow;
use crate::up::RustAutoHome;
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ENV_MIRROR_URL: &str = "RUSTAUTO_MIRROR_URL";
pub const ENV_MIRROR_TOKEN: &str = "RUSTAUTO_MIRROR_TOKEN";
pub const ENV_AUTH_TOKEN: &str = "RUSTAUTO_AUTH_TOKEN";
pub const ENV_CA_CERT: &str = "RUSTAUTO_CA_CERT";
pub const ENV_HOST_TARGET: &str = "RUSTAUTO_HOST_TARGET";

/// Return the default RustAuto host target triple/slug for the current platform.
pub fn default_host_target() -> String {
    if let Ok(val) = env::var(ENV_HOST_TARGET)
        && !val.trim().is_empty()
    {
        return val.trim().to_string();
    }
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

/// Validate and normalize an HTTPS mirror origin (`https://host[:port]`).
///
/// Rejects non-HTTPS URLs, embedded credentials (`user:pass@`), and control characters.
pub fn normalize_mirror_origin(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("mirror URL must not be empty".to_string());
    }
    if trimmed
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'"' || b == b'\'')
    {
        return Err(format!(
            "mirror URL contains invalid characters: '{trimmed}'"
        ));
    }
    let rest = trimmed.strip_prefix("https://").ok_or_else(|| {
        format!("mirror URL must use https:// (refusing insecure URL '{trimmed}')")
    })?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("mirror URL missing host: '{trimmed}'"));
    }
    if authority.contains('@') {
        return Err(
            "mirror URL must not embed credentials; use 'rustauto-up auth login' or RUSTAUTO_MIRROR_TOKEN"
                .to_string(),
        );
    }
    Ok(format!("https://{}", authority.to_ascii_lowercase()))
}

/// Validate a full HTTPS download URL.
pub fn validate_https_url(raw_url: &str) -> Result<String, String> {
    let _ = normalize_mirror_origin(raw_url)?;
    Ok(raw_url.trim().to_string())
}

/// Path to `${RUSTAUTO_HOME}/credentials.toml`.
pub fn credentials_file_path(home: &RustAutoHome) -> PathBuf {
    home.root.join("credentials.toml")
}

/// Read stored mirror tokens from `${RUSTAUTO_HOME}/credentials.toml`.
fn load_credentials_map(home: &RustAutoHome) -> Result<BTreeMap<String, String>, String> {
    let path = credentials_file_path(home);
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("failed to read credentials file '{}': {e}", path.display()))?;

    let mut map = BTreeMap::new();
    let mut current_origin: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("[mirrors.\"")
            .and_then(|s| s.strip_suffix("\"]"))
        {
            current_origin = Some(rest.to_string());
            continue;
        }
        if line.starts_with('[') {
            current_origin = None;
            continue;
        }
        if let Some(origin) = &current_origin
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "token"
        {
            let val = v.trim();
            if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
                let unescaped = unescape_toml_string(&val[1..val.len() - 1]);
                if !unescaped.is_empty() {
                    map.insert(origin.clone(), unescaped);
                }
            }
        }
    }
    Ok(map)
}

fn escape_toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn unescape_toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn write_credentials_map(
    home: &RustAutoHome,
    map: &BTreeMap<String, String>,
) -> Result<(), String> {
    fs::create_dir_all(&home.root)
        .map_err(|e| format!("failed to create '{}': {e}", home.root.display()))?;
    let path = credentials_file_path(home);
    let mut body = String::from("# RustAuto mirror credentials (managed by rustauto-up auth)\n");
    for (origin, token) in map {
        body.push_str(&format!(
            "\n[mirrors.\"{}\"]\ntoken = \"{}\"\n",
            escape_toml_string(origin),
            escape_toml_string(token)
        ));
    }

    let tmp = home
        .root
        .join(format!(".credentials.toml.tmp.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("failed to create temp credentials file: {e}"))?;
    file.write_all(body.as_bytes())
        .map_err(|e| format!("failed to write temp credentials file: {e}"))?;
    drop(file);

    #[cfg(windows)]
    {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to finalize credentials file '{}': {err}",
            path.display()
        ));
    }
    Ok(())
}

/// Store a bearer token for `mirror_url` in `${RUSTAUTO_HOME}/credentials.toml`.
pub fn save_mirror_token(
    home: &RustAutoHome,
    mirror_url: &str,
    token: &str,
) -> Result<String, String> {
    let origin = normalize_mirror_origin(mirror_url)?;
    let trimmed_token = token.trim();
    if trimmed_token.is_empty() {
        return Err("authentication token must not be empty".to_string());
    }
    if trimmed_token.bytes().any(|b| b.is_ascii_control()) {
        return Err("authentication token must not contain control characters".to_string());
    }
    let mut map = load_credentials_map(home)?;
    map.insert(origin.clone(), trimmed_token.to_string());
    write_credentials_map(home, &map)?;
    Ok(origin)
}

/// Remove stored credentials for a specific mirror URL, or all mirrors if `mirror_url` is `None`.
pub fn remove_mirror_token(home: &RustAutoHome, mirror_url: Option<&str>) -> Result<usize, String> {
    let mut map = load_credentials_map(home)?;
    let removed = if let Some(url) = mirror_url {
        let origin = normalize_mirror_origin(url)?;
        usize::from(map.remove(&origin).is_some())
    } else {
        let n = map.len();
        map.clear();
        n
    };
    if map.is_empty() {
        let path = credentials_file_path(home);
        if path.is_file() {
            fs::remove_file(&path).map_err(|e| {
                format!(
                    "failed to remove credentials file '{}': {e}",
                    path.display()
                )
            })?;
        }
    } else {
        write_credentials_map(home, &map)?;
    }
    Ok(removed)
}

/// List mirror origins that have stored credentials (never exposes tokens).
pub fn list_configured_mirror_origins(home: &RustAutoHome) -> Result<Vec<String>, String> {
    let map = load_credentials_map(home)?;
    Ok(map.into_keys().collect())
}

/// Resolve the bearer token for `mirror_url` (env vars override stored credentials).
pub fn resolve_mirror_token(
    home: &RustAutoHome,
    mirror_url: &str,
) -> Result<Option<String>, String> {
    for var in [ENV_MIRROR_TOKEN, ENV_AUTH_TOKEN] {
        if let Ok(val) = env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                if trimmed.bytes().any(|b| b.is_ascii_control()) {
                    return Err(format!(
                        "environment variable {var} contains control characters"
                    ));
                }
                return Ok(Some(trimmed.to_string()));
            }
        }
    }
    let origin = normalize_mirror_origin(mirror_url)?;
    let map = load_credentials_map(home)?;
    Ok(map.get(&origin).cloned())
}

/// Resolve custom CA certificate bundle path from CLI flag, manifest, or environment.
pub fn resolve_ca_cert(
    cli_ca_cert: Option<&Path>,
    manifest_ca_cert: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = cli_ca_cert {
        return Some(p.to_path_buf());
    }
    if let Some(p) = manifest_ca_cert {
        return Some(p.to_path_buf());
    }
    for var in [ENV_CA_CERT, "SSL_CERT_FILE", "CURL_CA_BUNDLE"] {
        if let Some(val) = env::var_os(var).filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(val));
        }
    }
    None
}

fn curl_binary() -> OsStringOrStr {
    if let Ok(custom) = env::var("RUSTAUTO_CURL")
        && !custom.trim().is_empty()
    {
        return OsStringOrStr::Owned(custom);
    }
    #[cfg(windows)]
    {
        OsStringOrStr::Static("curl.exe")
    }
    #[cfg(not(windows))]
    {
        OsStringOrStr::Static("curl")
    }
}

enum OsStringOrStr {
    Static(&'static str),
    Owned(String),
}

impl OsStringOrStr {
    fn as_str(&self) -> &str {
        match self {
            Self::Static(s) => s,
            Self::Owned(s) => s.as_str(),
        }
    }
}

fn scrub_token(text: &str, token: Option<&str>) -> String {
    match token {
        Some(t) if !t.is_empty() => text.replace(t, "[REDACTED]"),
        _ => text.to_string(),
    }
}

fn escape_curl_config_value(val: &str) -> String {
    let mut out = String::with_capacity(val.len());
    for ch in val.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out
}

/// Download `url` over HTTPS into `dest_path`, honoring `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`,
/// custom CA certificates, and optional Bearer authentication (never leaking tokens in argv/logs).
pub fn https_download_to_file(
    url: &str,
    dest_path: &Path,
    ca_cert: Option<&Path>,
    token: Option<&str>,
) -> Result<(), String> {
    let validated_url = validate_https_url(url)?;
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create download directory '{}': {e}",
                parent.display()
            )
        })?;
    }

    let curl = curl_binary();
    let mut cmd = Command::new(curl.as_str());
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--config",
        "-",
        "--output",
    ])
    .arg(dest_path);

    if let Some(ca) = ca_cert {
        if !ca.is_file() {
            return Err(format!("CA certificate file not found: '{}'", ca.display()));
        }
        cmd.arg("--cacert").arg(ca);
    }

    // Pass URL and optional Authorization header via stdin so secrets never appear in process argv.
    let mut stdin_cfg = format!("url = \"{}\"\n", escape_curl_config_value(&validated_url));
    if let Some(tok) = token {
        if tok.bytes().any(|b| b.is_ascii_control()) {
            return Err("authentication token contains invalid control characters".to_string());
        }
        stdin_cfg.push_str(&format!(
            "header = \"Authorization: Bearer {}\"\n",
            escape_curl_config_value(tok)
        ));
    }

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed to invoke '{}' for HTTPS download: {e}",
            curl.as_str()
        )
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_cfg.as_bytes())
            .map_err(|e| format!("failed to pass HTTPS request config to curl: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for curl: {e}"))?;
    if !output.status.success() {
        let _ = fs::remove_file(dest_path);
        let raw_stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let safe_stderr = scrub_token(&raw_stderr, token);
        return Err(format!(
            "HTTPS download failed for '{validated_url}': {safe_stderr}"
        ));
    }
    Ok(())
}

/// Result of downloading a signed release from a remote HTTPS mirror.
#[derive(Debug, Clone)]
pub struct DownloadedRelease {
    pub archive_path: PathBuf,
    pub remote_manifest_bytes: Option<Vec<u8>>,
    pub remote_sig_verified_key_id: Option<String>,
}

/// Download a signed release for `version` from `mirror_url` into `work_dir`.
///
/// Supports both:
/// 1. Indexed mirrors hosting `<mirror>/releases/<version>/index.json`, and
/// 2. Direct static mirrors hosting `<mirror>/releases/<version>/rustauto-<version>-<host>.tar.gz`
///    alongside `MANIFEST.sha256` and `MANIFEST.sha256.sig`.
///
/// If remote `MANIFEST.sha256` + `MANIFEST.sha256.sig` are present on the mirror, their Ed25519
/// signature is verified BEFORE downloading the archive tarball.
pub fn download_release_from_mirror(
    home: &RustAutoHome,
    mirror_url: &str,
    version: &str,
    host_target: Option<&str>,
    ca_cert: Option<&Path>,
    trusted_keys: &[TrustedPublicKey],
    work_dir: &Path,
) -> Result<DownloadedRelease, String> {
    let base = validate_https_url(mirror_url)?;
    let base = base.trim_end_matches('/');
    let token = resolve_mirror_token(home, base)?;
    let host = host_target
        .map(str::to_string)
        .unwrap_or_else(default_host_target);

    let release_base = format!("{base}/releases/{version}");
    let default_archive_name = format!("rustauto-{version}-{host}.tar.gz");

    let mut archive_rel = default_archive_name.clone();
    let mut expected_archive_sha256: Option<String> = None;
    let mut manifest_rel = "MANIFEST.sha256".to_string();
    let mut sig_rel = "MANIFEST.sha256.sig".to_string();

    // 1. Attempt to fetch optional release index JSON.
    let index_path = work_dir.join("index.json");
    let index_url = format!("{release_base}/index.json");
    if https_download_to_file(&index_url, &index_path, ca_cert, token.as_deref()).is_ok() {
        let index_raw = fs::read_to_string(&index_path)
            .map_err(|e| format!("failed to read downloaded index.json: {e}"))?;
        let parsed = parse_json(&index_raw)
            .map_err(|e| format!("failed to parse mirror index.json from '{index_url}': {e}"))?;
        if let Some(obj) = parsed.as_object() {
            // Support either top-level fields or nested targets.<host>.
            let target_obj = obj
                .get("targets")
                .and_then(|v| v.as_object())
                .and_then(|m| m.get(&host))
                .and_then(|v| v.as_object())
                .unwrap_or(obj);

            if let Some(a) = target_obj.get("archive").and_then(|v| v.as_str())
                && !a.is_empty()
            {
                archive_rel = a.to_string();
            }
            if let Some(s) = target_obj.get("sha256").and_then(|v| v.as_str())
                && !s.is_empty()
            {
                expected_archive_sha256 = Some(s.to_string());
            }
            if let Some(m) = target_obj.get("manifest").and_then(|v| v.as_str())
                && !m.is_empty()
            {
                manifest_rel = m.to_string();
            }
            if let Some(sig) = target_obj.get("signature").and_then(|v| v.as_str())
                && !sig.is_empty()
            {
                sig_rel = sig.to_string();
            }
        }
    }

    // 2. Fetch remote MANIFEST.sha256 and MANIFEST.sha256.sig if hosted on the mirror,
    //    and verify the Ed25519 signature BEFORE downloading the archive tarball.
    let remote_manifest_path = work_dir.join("remote-MANIFEST.sha256");
    let remote_sig_path = work_dir.join("remote-MANIFEST.sha256.sig");
    let manifest_url = resolve_mirror_asset_url(&release_base, &manifest_rel)?;
    let sig_url = resolve_mirror_asset_url(&release_base, &sig_rel)?;

    let mut remote_manifest_bytes = None;
    let mut remote_sig_verified_key_id = None;

    if https_download_to_file(
        &manifest_url,
        &remote_manifest_path,
        ca_cert,
        token.as_deref(),
    )
    .is_ok()
    {
        https_download_to_file(&sig_url, &remote_sig_path, ca_cert, token.as_deref()).map_err(
            |e| {
                format!(
                    "mirror hosts '{manifest_url}' but detached signature '{sig_url}' could not be downloaded: {e}"
                )
            },
        )?;
        let m_bytes = fs::read(&remote_manifest_path)
            .map_err(|e| format!("failed to read downloaded manifest: {e}"))?;
        let s_bytes = fs::read(&remote_sig_path)
            .map_err(|e| format!("failed to read downloaded signature: {e}"))?;
        let sig = parse_detached_signature(&s_bytes)?;
        let key_id = verify_with_keyring(trusted_keys, &m_bytes, &sig).map_err(|e| {
            format!(
                "remote manifest Ed25519 signature verification failed for '{manifest_url}': {e}"
            )
        })?;
        remote_manifest_bytes = Some(m_bytes);
        remote_sig_verified_key_id = Some(key_id);
    }

    // 3. Download the archive tarball and verify its SHA-256 if specified in index.json.
    let archive_url = resolve_mirror_asset_url(&release_base, &archive_rel)?;
    let archive_file_name = Path::new(&archive_rel)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&default_archive_name);
    let archive_path = work_dir.join(archive_file_name);

    https_download_to_file(&archive_url, &archive_path, ca_cert, token.as_deref())?;

    if let Some(expected) = expected_archive_sha256 {
        let actual = sha256_file_nofollow(&archive_path)
            .map_err(|e| format!("failed to hash downloaded archive: {e}"))?;
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = fs::remove_file(&archive_path);
            return Err(format!(
                "downloaded archive SHA-256 mismatch for '{archive_url}' (expected {expected}, got {actual})"
            ));
        }
    }

    Ok(DownloadedRelease {
        archive_path,
        remote_manifest_bytes,
        remote_sig_verified_key_id,
    })
}

fn resolve_mirror_asset_url(release_base: &str, rel_or_url: &str) -> Result<String, String> {
    if rel_or_url.starts_with("https://") {
        validate_https_url(rel_or_url)
    } else if rel_or_url.starts_with("http://") {
        Err(format!(
            "refusing insecure http:// asset URL '{rel_or_url}'"
        ))
    } else {
        let clean = rel_or_url.trim_start_matches("./").trim_start_matches('/');
        if clean.contains("..") {
            return Err(format!(
                "refusing mirror asset path containing '..': '{rel_or_url}'"
            ));
        }
        validate_https_url(&format!("{release_base}/{clean}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_fs::PrivateTempDir;

    #[test]
    fn normalizes_and_validates_https_mirror_origins() {
        assert_eq!(
            normalize_mirror_origin("https://Artifacts.Corp.Example:8443/rustauto/releases")
                .unwrap(),
            "https://artifacts.corp.example:8443"
        );
        assert!(normalize_mirror_origin("http://insecure.example/rustauto").is_err());
        assert!(normalize_mirror_origin("https://user:pass@mirror.example/").is_err());
        assert!(normalize_mirror_origin("https://mirror.example/\nheader").is_err());
    }

    #[test]
    fn credential_store_persists_without_leaking_and_sets_0600() {
        let tmp = PrivateTempDir::new("rustauto-cred-test").unwrap();
        let home = RustAutoHome::from_root(tmp.path().to_path_buf());

        let origin =
            save_mirror_token(&home, "https://Mirror.Corp.Example/rustauto", "s3cr3t-tok").unwrap();
        assert_eq!(origin, "https://mirror.corp.example");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(credentials_file_path(&home))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let origins = list_configured_mirror_origins(&home).unwrap();
        assert_eq!(origins, vec!["https://mirror.corp.example".to_string()]);

        let map = load_credentials_map(&home).unwrap();
        assert_eq!(
            map.get("https://mirror.corp.example").map(String::as_str),
            Some("s3cr3t-tok")
        );

        assert_eq!(
            remove_mirror_token(&home, Some("https://mirror.corp.example")).unwrap(),
            1
        );
        assert!(!credentials_file_path(&home).exists());
    }

    #[test]
    fn scrub_token_redacts_secrets_in_errors() {
        let err = "curl: (22) Authorization: Bearer super-secret-token failed";
        let scrubbed = scrub_token(err, Some("super-secret-token"));
        assert!(!scrubbed.contains("super-secret-token"));
        assert!(scrubbed.contains("[REDACTED]"));
    }
}
