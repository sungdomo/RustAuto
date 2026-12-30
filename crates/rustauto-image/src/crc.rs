//! Post-link automotive CRC-32 profiles for ECU flash images.
//!
//! Reuses [`rustauto_bmhd::ieee802_3_crc32`] for the canonical IEEE 802.3 profile
//! and provides common automotive bootloader CRC-32 profiles with zero external dependencies.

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

/// Byte order used when writing a 32-bit CRC checksum into the flash image.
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

const IEEE_TABLE: [u32; 256] = make_reflected_table(0xEDB8_8320);
const AUTOSAR_P4_TABLE: [u32; 256] = make_reflected_table(0xC8DF_352F);
const CASTAGNOLI_TABLE: [u32; 256] = make_reflected_table(0x82F6_3B78);
const MPEG2_TABLE: [u32; 256] = make_normal_table(0x04C1_1DB7);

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
            CrcEndianness::parse("little").unwrap(),
            CrcEndianness::Little
        );
        assert_eq!(CrcEndianness::parse("be").unwrap(), CrcEndianness::Big);
        assert!(CrcEndianness::parse("middle").is_err());
    }
}
