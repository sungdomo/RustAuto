use rustauto_targets::Architecture;

pub const DEFAULT_HALT_SYMBOL: &str = "_halt";
pub const DEFAULT_HIL_MAILBOX_ADDR: u32 = 0x7003_0000;
pub const RH850_U2B24E_MAILBOX_ADDR: u32 = 0xFDE0_0000;
pub const ENV_RUSTAUTO_GDB_TARGET: &str = "RUSTAUTO_GDB_TARGET";

/// Canonical TC4D9XP RAM windows `[lo, hi)` matching `scripts/elf32_util.py`.
pub const TC4D9_PSPR0_RANGE: (u32, u32) = (0x7010_0000, 0x7011_0000);
pub const TC4D9_DSPR0_RANGE: (u32, u32) = (0x7001_0000, 0x7003_8000);

/// Canonical AURIX TC3xx CPU0 RAM windows `[lo, hi)` matching `bsp/tricore-tc3xx/memory.x`.
pub const TC3XX_PSPR0_RANGE: (u32, u32) = (0x7010_0000, 0x7011_0000);
pub const TC3XX_DSPR0_RANGE: (u32, u32) = (0x7000_0000, 0x7003_C000);

/// Canonical Renesas RH850/U2B24E RAM windows `[lo, hi)` matching `scripts/elf32_util.py`
/// and `scripts/hil-u2b24e.py`.
pub const U2B24E_LOCAL_RAM_RANGE: (u32, u32) = (0xFDE0_0000, 0xFDE1_0000);
pub const U2B24E_CLUSTER_RAM_RANGE: (u32, u32) = (0xFE00_0000, 0xFE06_0000);

pub const WINIDEA_MAILBOX_SIZE: u32 = 16;
pub const WINIDEA_MAILBOX_MAGIC: u32 = 0xC0DE_0010;

/// How QEMU / GDB-RSP retrieves the dumped payload byte length after hitting `_halt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QemuLengthStrategy {
    /// Read TriCore `$d2` from the GDB-RSP `g` register packet.
    TriCoreRegD2,
    /// Read a 32-bit little-endian byte length from a named ELF symbol (e.g. `g_prof_len`)
    /// or fall back to the target's HIL mailbox header `[magic, size, reserved, ok]`.
    SymbolOrMailbox { len_symbol: &'static str },
}

/// Built-in target extraction profile describing RAM windows, HIL registers/mailbox,
/// and QEMU GDB-RSP settings for a supported microcontroller family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetProfile {
    pub name: &'static str,
    pub arch: Architecture,
    pub expected_elf_machine: u16,
    pub ram_windows: &'static [(u32, u32)],
    pub default_mailbox_addr: u32,
    pub winidea_startup_regs: &'static [(&'static str, u32)],
    pub default_qemu_bin: &'static str,
    pub default_qemu_machine: &'static str,
    pub default_qemu_cpu: &'static str,
    pub upstream_qemu_supported: bool,
    pub qemu_breakpoint_kind: u8,
    pub qemu_length_strategy: QemuLengthStrategy,
}

pub const TC4D9XP_RAM_WINDOWS: &[(u32, u32)] = &[TC4D9_PSPR0_RANGE, TC4D9_DSPR0_RANGE];
pub const TC3XX_RAM_WINDOWS: &[(u32, u32)] = &[TC3XX_PSPR0_RANGE, TC3XX_DSPR0_RANGE];
pub const U2B24E_RAM_WINDOWS: &[(u32, u32)] = &[U2B24E_LOCAL_RAM_RANGE, U2B24E_CLUSTER_RAM_RANGE];
pub const TRICORE_STARTUP_REGS: &[(&str, u32)] = &[("PSW", 0x0000_0B80)];
pub const RH850_STARTUP_REGS: &[(&str, u32)] = &[];

pub const TC4D9XP_PROFILE: TargetProfile = TargetProfile {
    name: "tc4d9xp",
    arch: Architecture::TriCore,
    expected_elf_machine: rustauto_elf::EM_TRICORE,
    ram_windows: TC4D9XP_RAM_WINDOWS,
    default_mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
    winidea_startup_regs: TRICORE_STARTUP_REGS,
    default_qemu_bin: "qemu-system-tricore",
    default_qemu_machine: "tricore_testboard",
    default_qemu_cpu: "tc49x",
    upstream_qemu_supported: true,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::TriCoreRegD2,
};

pub const TC3XX_PROFILE: TargetProfile = TargetProfile {
    name: "tc3xx",
    arch: Architecture::TriCore,
    expected_elf_machine: rustauto_elf::EM_TRICORE,
    ram_windows: TC3XX_RAM_WINDOWS,
    default_mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
    winidea_startup_regs: TRICORE_STARTUP_REGS,
    default_qemu_bin: "qemu-system-tricore",
    default_qemu_machine: "tricore_testboard",
    default_qemu_cpu: "tc37x",
    upstream_qemu_supported: true,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::TriCoreRegD2,
};

pub const RH850_U2B24E_PROFILE: TargetProfile = TargetProfile {
    name: "rh850-u2b24e",
    arch: Architecture::Rh850,
    expected_elf_machine: rustauto_elf::EM_V800,
    ram_windows: U2B24E_RAM_WINDOWS,
    default_mailbox_addr: RH850_U2B24E_MAILBOX_ADDR,
    winidea_startup_regs: RH850_STARTUP_REGS,
    default_qemu_bin: "qemu-system-rh850",
    default_qemu_machine: "rh850-u2b24e",
    default_qemu_cpu: "rh850g4mh",
    upstream_qemu_supported: false,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::SymbolOrMailbox {
        len_symbol: "g_prof_len",
    },
};

pub const TARGET_PROFILES: &[&TargetProfile] =
    &[&TC4D9XP_PROFILE, &TC3XX_PROFILE, &RH850_U2B24E_PROFILE];

/// Look up a built-in [`TargetProfile`] by profile name or canonical alias.
pub fn lookup_target_profile(name: &str) -> Result<&'static TargetProfile, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "tc4d9xp" | "tc4d9" | "tc4xx" | "tc49x" => Ok(&TC4D9XP_PROFILE),
        "tc3xx" | "tc37x" | "tc39x" => Ok(&TC3XX_PROFILE),
        "rh850-u2b24e" | "u2b24e" | "rh850" => Ok(&RH850_U2B24E_PROFILE),
        other => Err(format!(
            "unknown target profile '{other}' (expected one of: tc4d9xp, tc3xx, rh850-u2b24e)"
        )),
    }
}

/// Resolve the active [`TargetProfile`] from an optional explicit `--target-profile`
/// override or automatically from the `--target` triple.
pub fn resolve_target_profile(
    target: &str,
    explicit_profile: Option<&str>,
) -> Result<&'static TargetProfile, String> {
    if let Some(profile_name) = explicit_profile {
        return lookup_target_profile(profile_name);
    }
    let lowered = target.trim().to_ascii_lowercase();
    if lowered.starts_with("tricore-tc18") {
        Ok(&TC4D9XP_PROFILE)
    } else if lowered.starts_with("tricore-tc162") || lowered.starts_with("tricore") {
        Ok(&TC3XX_PROFILE)
    } else if lowered.starts_with("rh850") {
        Ok(&RH850_U2B24E_PROFILE)
    } else {
        Err(format!(
            "cannot infer target extraction profile for target '{target}' (specify --target-profile tc4d9xp|tc3xx|rh850-u2b24e)"
        ))
    }
}

/// Resolve the active [`TargetProfile`] from an optional explicit `--target-profile`
/// override or automatically from an ELF32 binary's `e_machine` header.
pub fn resolve_target_profile_from_elf(
    elf_bytes: &[u8],
    explicit_profile: Option<&str>,
) -> Result<&'static TargetProfile, String> {
    if let Some(profile_name) = explicit_profile {
        return lookup_target_profile(profile_name);
    }
    let (hdr, _phdrs) = rustauto_elf::parse_elf32(elf_bytes)?;
    match hdr.e_machine {
        rustauto_elf::EM_TRICORE => Ok(&TC3XX_PROFILE),
        rustauto_elf::EM_V800 | 87 => Ok(&RH850_U2B24E_PROFILE),
        other => Err(format!(
            "cannot infer target profile from ELF e_machine={other} (specify --target-profile tc4d9xp|tc3xx|rh850-u2b24e)"
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerKind {
    Qemu,
    Gdb,
    WinIdea,
    None,
}

impl RunnerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::Gdb => "gdb",
            Self::WinIdea => "winidea",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WinIdeaConfig {
    pub workspace: String,
    pub winidea_bin: String,
    pub host: String,
    pub port: u16,
    pub mailbox_addr: u32,
    pub timeout_ms: u32,
    pub launch: bool,
    pub reboot_flash: bool,
}

impl Default for WinIdeaConfig {
    fn default() -> Self {
        Self {
            workspace: String::from("~/Documents/RustAuto.xjrf"),
            winidea_bin: String::from("/snap/bin/winidea"),
            host: String::from("127.0.0.1"),
            port: 5315,
            mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
            timeout_ms: 5000,
            launch: true,
            reboot_flash: false,
        }
    }
}

pub fn parse_u32_hex_or_dec(s: &str) -> Result<u32, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).map_err(|e| format!("invalid hex value '{s}': {e}"))
    } else {
        s.parse::<u32>()
            .map_err(|e| format!("invalid integer value '{s}': {e}"))
    }
}

fn parse_gdb_port(port_str: &str) -> Result<u16, String> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid port '{port_str}' in GDB target (expected 1..=65535)"
        ));
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| format!("invalid port '{port_str}' in GDB target (expected 1..=65535)"))?;
    if port == 0 {
        return Err("invalid port '0' in GDB target (expected 1..=65535)".to_string());
    }
    Ok(port)
}

fn is_valid_ipv6_addr(addr: &str) -> bool {
    if addr.is_empty() || !addr.contains(':') {
        return false;
    }
    let (host, zone) = match addr.split_once('%') {
        Some((h, z)) => (h, Some(z)),
        None => (addr, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
    {
        return false;
    }
    if let Some(z) = zone
        && (z.is_empty()
            || !z
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    {
        return false;
    }
    true
}

/// Validate a remote TCP GDB server address (`<host>:<port>`, `:<port>`, or
/// `[<ipv6>]:<port>`) and return a normalized address suitable for TCP connection.
pub fn parse_gdb_tcp_target(target: &str) -> Result<String, String> {
    if target.is_empty() {
        return Err("GDB target must not be empty (expected <host>:<port>)".to_string());
    }
    if target.starts_with('|') {
        return Err("GDB pipe targets starting with '|' are not supported over TCP".to_string());
    }
    if target
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii())
    {
        return Err(
            "GDB target must not contain whitespace, newlines, or control characters".to_string(),
        );
    }

    if let Some(rest) = target.strip_prefix('[') {
        let Some((addr, port_str)) = rest.split_once("]:") else {
            return Err(format!(
                "invalid IPv6 GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        };
        if !is_valid_ipv6_addr(addr) {
            return Err(format!(
                "invalid IPv6 address in GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        }
        let port = parse_gdb_port(port_str)?;
        return Ok(format!("[{addr}]:{port}"));
    }

    if let Some((host, port_str)) = target.split_once(':') {
        if port_str.contains(':') {
            return Err(format!(
                "invalid GDB target '{target}' (use [ipv6]:<port> for IPv6 addresses)"
            ));
        }
        let port = parse_gdb_port(port_str)?;
        if host.is_empty() {
            return Ok(format!("127.0.0.1:{port}"));
        }
        if host.starts_with('-')
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(format!(
                "invalid host '{host}' in GDB target '{target}' (expected <host>:<port> or [ipv6]:<port>)"
            ));
        }
        return Ok(format!("{host}:{port}"));
    }

    Err(format!(
        "invalid GDB target '{target}' (expected <host>:<port> or [ipv6]:<port>)"
    ))
}

pub fn in_ram_windows(addr: u32, size: u32, windows: &[(u32, u32)]) -> bool {
    let Some(end) = addr.checked_add(size) else {
        return false;
    };
    windows
        .iter()
        .any(|&(lo, hi)| addr >= lo && end <= hi && (size > 0 || addr < hi))
}

pub fn format_ram_windows(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}..0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Format RAM windows for the embedded winIDEA Python bridge (`0xlo:0xhi,...`).
pub fn format_ram_windows_arg(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}:0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Format architecture-specific startup register writes for the embedded winIDEA
/// Python bridge (`REG=0xval,...`, or empty string when none are required).
pub fn format_startup_regs_arg(regs: &[(&str, u32)]) -> String {
    regs.iter()
        .map(|&(name, val)| format!("{name}=0x{val:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn check_ram_range(
    addr: u32,
    size: u32,
    label: &str,
    profile_name: &str,
    windows: &[(u32, u32)],
) -> Result<(), String> {
    if !in_ram_windows(addr, size, windows) {
        return Err(format!(
            "refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed {profile_name} RAM windows: {})",
            format_ram_windows(windows)
        ));
    }
    Ok(())
}

pub fn check_profile_ram_range(
    addr: u32,
    size: u32,
    label: &str,
    profile: &TargetProfile,
) -> Result<(), String> {
    check_ram_range(addr, size, label, profile.name, profile.ram_windows)
}

pub fn validate_winidea_elf32_image_for_profile(
    bytes: &[u8],
    profile: &TargetProfile,
) -> Result<(), String> {
    let (hdr, phdrs) = rustauto_elf::parse_elf32(bytes)?;
    if hdr.e_machine != profile.expected_elf_machine {
        return Err(format!(
            "ELF e_machine mismatch for profile '{}': expected {} ({:?}), got {}",
            profile.name, profile.expected_elf_machine, profile.arch, hdr.e_machine
        ));
    }
    check_profile_ram_range(hdr.e_entry, 1, "ELF entry address", profile)?;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != rustauto_elf::PT_LOAD {
            continue;
        }
        if ph.p_filesz > ph.p_memsz {
            return Err(format!(
                "invalid PT_LOAD segment {idx}: p_filesz (0x{:x}) > p_memsz (0x{:x})",
                ph.p_filesz, ph.p_memsz
            ));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let file_end = ph
            .p_offset
            .checked_add(ph.p_filesz)
            .ok_or_else(|| format!("PT_LOAD segment {idx} file offset overflow"))?;
        if (file_end as usize) > bytes.len() {
            return Err(format!(
                "PT_LOAD segment {idx} exceeds ELF file size: p_offset=0x{:x} p_filesz=0x{:x} elf_len=0x{:x}",
                ph.p_offset,
                ph.p_filesz,
                bytes.len()
            ));
        }
        check_profile_ram_range(
            ph.p_paddr,
            ph.p_memsz,
            &format!("PT_LOAD segment {idx}"),
            profile,
        )?;
    }

    Ok(())
}

pub fn validate_winidea_addresses_for_profile(
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    check_profile_ram_range(halt_addr, 1, "halt symbol address", profile)?;
    check_profile_ram_range(buf_addr, 1, "profile buffer address", profile)?;
    check_profile_ram_range(
        mailbox_addr,
        WINIDEA_MAILBOX_SIZE,
        "winIDEA mailbox range",
        profile,
    )?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against `profile`'s allowed RAM
/// windows and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32_for_profile(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    validate_winidea_elf32_image_for_profile(bytes, profile)?;
    validate_winidea_addresses_for_profile(halt_addr, buf_addr, mailbox_addr, profile)?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against allowed TC4D9XP RAM windows
/// and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
) -> Result<(), String> {
    validate_winidea_elf32_for_profile(bytes, halt_addr, buf_addr, mailbox_addr, &TC4D9XP_PROFILE)
}
