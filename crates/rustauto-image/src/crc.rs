//! Post-link automotive CRC-32 and CRC-16 profiles for ECU flash images.
//!
//! Reuses [`rustauto_bmhd::ieee802_3_crc32`] for the canonical IEEE 802.3 profile
//! and provides common automotive bootloader CRC-32 and CRC-16 profiles with zero
//! external dependencies.

use rustauto_bmhd::ieee802_3_crc32;

/// Supported automotive CRC-32 algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Crc32Profile {
    /// IEEE 802.3 / Ethernet / AURIX BMHD / AUTOSAR CRC-32
    /// (poly `0x04C1_1DB7`, reflected `0xEDB8_8320`, init `0xFFFF_FFFF`, xorout `0xFFFF_FFFF`).
    /// Canonical check value for `"123456789"`: `0xCBF4_3926`.
    #[default]
    Ieee,
    /// AUTOSAR E2E Profile 4 CRC-32P4
    /// (poly `0xF4AC_FB13`, reflected `0xC8DF_352F`, init `0xFFFF_FFFF`, xorout `0xFFFF_FFFF`).
    /// Canonical check value for `"123456789"`: `0x1697_D06A`.
    AutosarP4,
    /// CRC-32C (Castagnoli)
    /// (poly `0x1EDC_6F41`, reflected `0x82F6_3B78`, init `0xFFFF_FFFF`, xorout `0xFFFF_FFFF`).
    /// Canonical check value for `"123456789"`: `0xE306_9283`.
    Castagnoli,
    /// CRC-32/MPEG-2 (non-reflected poly `0x04C1_1DB7`, init `0xFFFF_FFFF`, xorout `0x0000_0000`).
    /// Common in Renesas CC-RH `rlink -crc` and automotive bootloaders.
    /// Canonical check value for `"123456789"`: `0x0376_E6E7`.
    Mpeg2,
    /// CRC-32/BZIP2 (non-reflected poly `0x04C1_1DB7`, init `0xFFFF_FFFF`, xorout `0xFFFF_FFFF`).
    /// Canonical check value for `"123456789"`: `0xFC89_1918`.
    Bzip2,
}

impl Crc32Profile {
    /// Parse a CLI profile name into a [`Crc32Profile`].
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ieee" | "ieee802.3" | "ieee802_3" | "crc32" | "ethernet" => Ok(Self::Ieee),
            "autosar-p4" | "autosar_p4" | "crc32p4" | "p4" => Ok(Self::AutosarP4),
            "castagnoli" | "crc32c" | "iscsi" => Ok(Self::Castagnoli),
            "mpeg2" | "mpeg-2" | "crc32-mpeg2" => Ok(Self::Mpeg2),
            "bzip2" | "crc32-bzip2" => Ok(Self::Bzip2),
            other => Err(format!(
                "unsupported CRC-32 profile '{other}' (expected: ieee, autosar-p4, castagnoli, mpeg2, bzip2)"
            )),
        }
    }

    /// Return the canonical lowercase profile name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ieee => "ieee",
            Self::AutosarP4 => "autosar-p4",
            Self::Castagnoli => "castagnoli",
            Self::Mpeg2 => "mpeg2",
            Self::Bzip2 => "bzip2",
        }
    }

    /// Initial CRC-32 accumulator value for this profile.
    #[must_use]
    pub const fn init(self) -> u32 {
        match self {
            Self::Ieee | Self::AutosarP4 | Self::Castagnoli | Self::Mpeg2 | Self::Bzip2 => {
                0xFFFF_FFFF
            }
        }
    }

    /// Update a running CRC-32 state with `data` using a 256-entry lookup table.
    #[must_use]
    pub fn update(self, state: u32, data: &[u8]) -> u32 {
        match self {
            Self::Ieee => update_reflected_table(state, data, &IEEE_TABLE),
            Self::AutosarP4 => update_reflected_table(state, data, &AUTOSAR_P4_TABLE),
            Self::Castagnoli => update_reflected_table(state, data, &CASTAGNOLI_TABLE),
            Self::Mpeg2 => update_normal_table(state, data, &MPEG2_TABLE),
            Self::Bzip2 => update_normal_table(state, data, &MPEG2_TABLE),
        }
    }

    /// Finalize a running CRC-32 state into the final checksum.
    #[must_use]
    pub const fn finalize(self, state: u32) -> u32 {
        match self {
            Self::Ieee | Self::AutosarP4 | Self::Castagnoli | Self::Bzip2 => state ^ 0xFFFF_FFFF,
            Self::Mpeg2 => state,
        }
    }

    /// Compute the CRC-32 over `data` according to this profile.
    #[must_use]
    pub fn compute(self, data: &[u8]) -> u32 {
        match self {
            Self::Ieee => ieee802_3_crc32(data),
            _ => self.finalize(self.update(self.init(), data)),
        }
    }
}

/// Supported automotive CRC-16 algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crc16Profile {
    /// CRC-16/CCITT-FALSE / AUTOSAR CRC-16
    /// (non-reflected poly `0x1021`, init `0xFFFF`, xorout `0x0000`).
    /// Canonical check value for `"123456789"`: `0x29B1`.
    Ccitt,
    /// CRC-16/XMODEM
    /// (non-reflected poly `0x1021`, init `0x0000`, xorout `0x0000`).
    /// Canonical check value for `"123456789"`: `0x31C3`.
    Xmodem,
    /// CRC-16/MODBUS
    /// (poly `0x8005`, reflected `0xA001`, init `0xFFFF`, xorout `0x0000`).
    /// Canonical check value for `"123456789"`: `0x4B37`.
    Modbus,
}

impl Crc16Profile {
    /// Parse a CLI profile name into a [`Crc16Profile`].
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "crc16-ccitt" | "crc16_ccitt" | "ccitt" | "crc16-ccitt-false" | "ccitt-false"
            | "autosar-crc16" | "crc16" => Ok(Self::Ccitt),
            "crc16-xmodem" | "crc16_xmodem" | "xmodem" => Ok(Self::Xmodem),
            "crc16-modbus" | "crc16_modbus" | "modbus" => Ok(Self::Modbus),
            other => Err(format!(
                "unsupported CRC-16 profile '{other}' (expected: crc16-ccitt, crc16-xmodem, crc16-modbus)"
            )),
        }
    }

    /// Return the canonical lowercase profile name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ccitt => "crc16-ccitt",
            Self::Xmodem => "crc16-xmodem",
            Self::Modbus => "crc16-modbus",
        }
    }

    /// Initial CRC-16 accumulator value for this profile.
    #[must_use]
    pub const fn init(self) -> u16 {
        match self {
            Self::Ccitt | Self::Modbus => 0xFFFF,
            Self::Xmodem => 0x0000,
        }
    }

    /// Update a running CRC-16 state with `data` using a 256-entry lookup table.
    #[must_use]
    pub fn update(self, state: u16, data: &[u8]) -> u16 {
        match self {
            Self::Ccitt | Self::Xmodem => update_normal_table_u16(state, data, &CRC16_CCITT_TABLE),
            Self::Modbus => update_reflected_table_u16(state, data, &CRC16_MODBUS_TABLE),
        }
    }

    /// Finalize a running CRC-16 state into the final checksum.
    #[must_use]
    pub const fn finalize(self, state: u16) -> u16 {
        match self {
            Self::Ccitt | Self::Xmodem | Self::Modbus => state,
        }
    }

    /// Compute the CRC-16 over `data` according to this profile.
    #[must_use]
    pub fn compute(self, data: &[u8]) -> u16 {
        self.finalize(self.update(self.init(), data))
    }
}

/// Unified CRC profile covering both 32-bit and 16-bit automotive CRC algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrcProfile {
    Crc32(Crc32Profile),
    Crc16(Crc16Profile),
}

impl Default for CrcProfile {
    fn default() -> Self {
        Self::Crc32(Crc32Profile::Ieee)
    }
}

impl From<Crc32Profile> for CrcProfile {
    fn from(profile: Crc32Profile) -> Self {
        Self::Crc32(profile)
    }
}

impl From<Crc16Profile> for CrcProfile {
    fn from(profile: Crc16Profile) -> Self {
        Self::Crc16(profile)
    }
}

impl CrcProfile {
    /// Parse a CLI profile name into either a CRC-32 or CRC-16 profile.
    pub fn parse(raw: &str) -> Result<Self, String> {
        if let Ok(p) = Crc32Profile::parse(raw) {
            return Ok(Self::Crc32(p));
        }
        if let Ok(p) = Crc16Profile::parse(raw) {
            return Ok(Self::Crc16(p));
        }
        Err(format!(
            "unsupported CRC profile '{}' (expected: ieee, autosar-p4, castagnoli, mpeg2, bzip2, crc16-ccitt, crc16-xmodem, crc16-modbus)",
            raw.trim()
        ))
    }

    /// Return the canonical lowercase profile name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Crc32(p) => p.as_str(),
            Self::Crc16(p) => p.as_str(),
        }
    }

    /// Size of the stored checksum in bytes (`4` for CRC-32, `2` for CRC-16).
    #[must_use]
    pub const fn width_bytes(self) -> usize {
        match self {
            Self::Crc32(_) => 4,
            Self::Crc16(_) => 2,
        }
    }

    /// Bit width of the checksum (`32` or `16`).
    #[must_use]
    pub const fn bit_width(self) -> u8 {
        match self {
            Self::Crc32(_) => 32,
            Self::Crc16(_) => 16,
        }
    }

    /// Format a computed checksum as a zero-padded lowercase hex string matching the profile width.
    #[must_use]
    pub fn format_checksum(self, checksum: u32) -> String {
        match self {
            Self::Crc32(_) => format!("0x{checksum:08x}"),
            Self::Crc16(_) => format!("0x{:04x}", checksum as u16),
        }
    }

    /// Encode a computed checksum into 2 or 4 bytes in the requested endianness.
    #[must_use]
    pub fn encode_checksum(self, checksum: u32, endianness: CrcEndianness) -> Vec<u8> {
        match self {
            Self::Crc32(_) => endianness.to_bytes(checksum).to_vec(),
            Self::Crc16(_) => endianness.to_bytes_u16(checksum as u16).to_vec(),
        }
    }
}

/// Byte order used when writing a CRC checksum into the flash image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrcEndianness {
    #[default]
    Little,
    Big,
}

impl CrcEndianness {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "little" | "le" => Ok(Self::Little),
            "big" | "be" => Ok(Self::Big),
            other => Err(format!(
                "invalid CRC endianness '{other}' (expected: little or big)"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Little => "little",
            Self::Big => "big",
        }
    }

    #[must_use]
    pub const fn to_bytes(self, value: u32) -> [u8; 4] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }

    #[must_use]
    pub const fn to_bytes_u16(self, value: u16) -> [u8; 2] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }
}

const fn make_reflected_table(poly_reflected: u32) -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ poly_reflected;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const fn make_normal_table(poly: u32) -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 0x8000_0000) != 0 {
                crc = (crc << 1) ^ poly;
            } else {
                crc <<= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const fn make_reflected_table_u16(poly_reflected: u16) -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u16;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ poly_reflected;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const fn make_normal_table_u16(poly: u16) -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ poly;
            } else {
                crc <<= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const IEEE_TABLE: [u32; 256] = make_reflected_table(0xEDB8_8320);
const AUTOSAR_P4_TABLE: [u32; 256] = make_reflected_table(0xC8DF_352F);
const CASTAGNOLI_TABLE: [u32; 256] = make_reflected_table(0x82F6_3B78);
const MPEG2_TABLE: [u32; 256] = make_normal_table(0x04C1_1DB7);
const CRC16_CCITT_TABLE: [u16; 256] = make_normal_table_u16(0x1021);
const CRC16_MODBUS_TABLE: [u16; 256] = make_reflected_table_u16(0xA001);

fn update_reflected_table(mut crc: u32, data: &[u8], table: &[u32; 256]) -> u32 {
    for &byte in data {
        let idx = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = (crc >> 8) ^ table[idx];
    }
    crc
}

fn update_normal_table(mut crc: u32, data: &[u8], table: &[u32; 256]) -> u32 {
    for &byte in data {
        let idx = (((crc >> 24) ^ u32::from(byte)) & 0xFF) as usize;
        crc = (crc << 8) ^ table[idx];
    }
    crc
}

fn update_reflected_table_u16(mut crc: u16, data: &[u8], table: &[u16; 256]) -> u16 {
    for &byte in data {
        let idx = ((crc ^ u16::from(byte)) & 0xFF) as usize;
        crc = (crc >> 8) ^ table[idx];
    }
    crc
}

fn update_normal_table_u16(mut crc: u16, data: &[u8], table: &[u16; 256]) -> u16 {
    for &byte in data {
        let idx = (((crc >> 8) ^ u16::from(byte)) & 0xFF) as usize;
        crc = (crc << 8) ^ table[idx];
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_check_vectors_for_all_profiles() {
        let input = b"123456789";
        assert_eq!(Crc32Profile::Ieee.compute(input), 0xCBF4_3926);
        assert_eq!(Crc32Profile::AutosarP4.compute(input), 0x1697_D06A);
        assert_eq!(Crc32Profile::Castagnoli.compute(input), 0xE306_9283);
        assert_eq!(Crc32Profile::Mpeg2.compute(input), 0x0376_E6E7);
        assert_eq!(Crc32Profile::Bzip2.compute(input), 0xFC89_1918);
    }

    #[test]
    fn canonical_check_vectors_for_crc16_profiles() {
        let input = b"123456789";
        assert_eq!(Crc16Profile::Ccitt.compute(input), 0x29B1);
        assert_eq!(Crc16Profile::Xmodem.compute(input), 0x31C3);
        assert_eq!(Crc16Profile::Modbus.compute(input), 0x4B37);

        // Verify chunked streaming update matches single-shot compute.
        for profile in [
            Crc16Profile::Ccitt,
            Crc16Profile::Xmodem,
            Crc16Profile::Modbus,
        ] {
            let st = profile.update(profile.init(), b"1234");
            let st = profile.update(st, b"56789");
            assert_eq!(profile.finalize(st), profile.compute(input));
        }
    }

    #[test]
    fn parses_profile_and_endianness_aliases() {
        assert_eq!(Crc32Profile::parse("ieee").unwrap(), Crc32Profile::Ieee);
        assert_eq!(
            Crc32Profile::parse("autosar-p4").unwrap(),
            Crc32Profile::AutosarP4
        );
        assert_eq!(
            Crc32Profile::parse("crc32c").unwrap(),
            Crc32Profile::Castagnoli
        );
        assert_eq!(Crc32Profile::parse("mpeg2").unwrap(), Crc32Profile::Mpeg2);
        assert_eq!(Crc32Profile::parse("bzip2").unwrap(), Crc32Profile::Bzip2);
        assert!(Crc32Profile::parse("unknown").is_err());

        assert_eq!(
            Crc16Profile::parse("crc16-ccitt").unwrap(),
            Crc16Profile::Ccitt
        );
        assert_eq!(
            Crc16Profile::parse("crc16-xmodem").unwrap(),
            Crc16Profile::Xmodem
        );
        assert_eq!(
            Crc16Profile::parse("crc16-modbus").unwrap(),
            Crc16Profile::Modbus
        );
        assert!(Crc16Profile::parse("unknown").is_err());

        assert_eq!(
            CrcProfile::parse("ieee").unwrap(),
            CrcProfile::Crc32(Crc32Profile::Ieee)
        );
        assert_eq!(
            CrcProfile::parse("crc16-ccitt").unwrap(),
            CrcProfile::Crc16(Crc16Profile::Ccitt)
        );
        assert_eq!(
            CrcProfile::parse("crc16-xmodem").unwrap(),
            CrcProfile::Crc16(Crc16Profile::Xmodem)
        );
        assert_eq!(
            CrcProfile::parse("crc16-modbus").unwrap(),
            CrcProfile::Crc16(Crc16Profile::Modbus)
        );
        assert!(CrcProfile::parse("sha256").is_err());

        assert_eq!(
            CrcEndianness::parse("little").unwrap(),
            CrcEndianness::Little
        );
        assert_eq!(CrcEndianness::parse("be").unwrap(), CrcEndianness::Big);
        assert!(CrcEndianness::parse("middle").is_err());
    }
}
