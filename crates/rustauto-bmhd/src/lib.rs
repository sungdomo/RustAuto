#![no_std]
#![deny(missing_docs)]

//! Zero-dependency `#![no_std]` compile-time Boot Mode Header (BMHD) generator
//! for Infineon AURIX TC3xx (TC1.6.2) and AURIX TC4xx (TC1.8) User Configuration
//! Blocks (UCB), plus compile-time Option Byte (`OPBT`) generation for Renesas
//! RH850/U2x (G4MH) devices.
//!
//! Both [`Tc3xxBmhd`] and [`Tc4xxBmhd`] are `#[repr(C)]` 512-byte (`0x200`) UCB
//! images whose IEEE 802.3 CRC-32 (`crcbmhd`) and bitwise-inverted confirmation
//! (`crcbmhd_n = !crcbmhd`) fields are computed at compile time via `const fn`.
//! [`Rh850OptionBytes`] is a `#[repr(C)]` 32-byte (`0x20`) RH850/U2x Option Byte
//! block mapped to `.opbt`.
//!
//! # Example
//!
//! The `STAD` start address passed to [`Tc3xxBmhd`] / [`Tc4xxBmhd`] must match
//! the linked ELF entry point (`_start`, placed at `0x8000_0000` by the default
//! TriCore Flash linker scripts):
//!
//! ```no_run
//! use rustauto_bmhd::{
//!     Rh850OptionBytes, Tc3xxBmhd, Tc4xxBmhd, BMI_TC3XX_DEFAULT, BMI_TC4XX_DEFAULT,
//! };
//!
//! #[unsafe(link_section = ".bmhd_0")]
//! #[used]
//! static BMHD0_TC3XX: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
//!
//! #[unsafe(link_section = ".bmhd_0")]
//! #[used]
//! static BMHD0_TC4XX: Tc4xxBmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
//!
//! #[unsafe(link_section = ".opbt")]
//! #[used]
//! static RH850_OPBT: Rh850OptionBytes = Rh850OptionBytes::default_u2x();
//! ```

pub mod rh850;

pub use rh850::{
    OPBT_DEFAULT_WORDS, OPBT0_DEFAULT, OPBT0_OCD_ENABLE_BIT, RH850_OPBT_ORIGIN, RH850_OPBT_SECTION,
    RH850_OPBT_SIZE, RH850_OPBT_WORD_COUNT, Rh850OptionBytes,
};

/// Magic Boot Mode Header identifier (`0xB359`) required by AURIX BootROM.
pub const BMHD_ID: u16 = 0xB359;

/// UCB confirmation code: UNLOCKED (`0x4321_1234`), valid for development and
/// erasable/reprogrammable UCB blocks.
pub const CONFIRMATION_UNLOCKED: u32 = 0x4321_1234;

/// UCB confirmation code: CONFIRMED (`0x57B5_327F`), write-protected/confirmed
/// UCB state.
pub const CONFIRMATION_CONFIRMED: u32 = 0x57B5_327F;

/// AURIX TC3xx `UCB_BMHD0_ORIG` base address (`0xAF40_0000`).
pub const TC3XX_UCB_BMHD0_ORIG: u32 = 0xAF40_0000;

/// AURIX TC3xx `UCB_BMHD0_COPY` base address (`0xAF40_1000`).
pub const TC3XX_UCB_BMHD0_COPY: u32 = 0xAF40_1000;

/// AURIX TC4xx `UCB_RTC_BMHD0_ORIG` base address in DMU UCB (`0xAE40_4800`).
pub const TC4XX_UCB_BMHD0_ORIG: u32 = 0xAE40_4800;

/// AURIX TC4xx `UCB_RTC_BMHD0_COPY` base address in DMU UCB (`0xAE40_5000`).
pub const TC4XX_UCB_BMHD0_COPY: u32 = 0xAE40_5000;

/// Default AURIX TC3xx Boot Mode Index (`0x00FE`: internal start from Flash,
/// lockstep enabled on available cores, HWCFG pins disabled).
pub const BMI_TC3XX_DEFAULT: u16 = 0x00FE;

/// Default AURIX TC4xx Boot Mode Index (`0x000F`: internal start from Flash,
/// lockstep enabled, standard SSW boot).
pub const BMI_TC4XX_DEFAULT: u16 = 0x000F;

/// Size in bytes of a single UCB BMHD image (`512` bytes / `0x200`).
pub const BMHD_SIZE: usize = 512;

/// Reflected IEEE 802.3 CRC-32 polynomial (`0xEDB8_8320`, bit-reversal of `0x04C1_1DB7`).
const CRC32_IEEE_POLY_REFLECTED: u32 = 0xEDB8_8320;

/// Compute the standard IEEE 802.3 CRC-32 (reflected polynomial `0xEDB8_8320`,
/// initial value `0xFFFF_FFFF`, final XOR `0xFFFF_FFFF`) at compile time.
#[must_use]
pub const fn ieee802_3_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut i = 0;
    while i < data.len() {
        crc ^= data[i] as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ CRC32_IEEE_POLY_REFLECTED;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        i += 1;
    }
    !crc
}

/// AURIX TC3xx (TC1.6.2) 512-byte UCB Boot Mode Header (`UCB_BMHD0_ORIG` / `COPY`).
///
/// Byte layout per Infineon AURIX TC3xx User Manual:
/// - `0x000..0x002`: `bmi` (`u16`) — Boot Mode Index
/// - `0x002..0x004`: `bmhdid` (`u16`) — `0xB359`
/// - `0x004..0x008`: `stad` (`u32`) — User code start address in PFLASH
/// - `0x008..0x00C`: `crcbmhd` (`u32`) — IEEE 802.3 CRC-32 over `0x000..0x008`
/// - `0x00C..0x010`: `crcbmhd_n` (`u32`) — bitwise inverse `!crcbmhd`
/// - `0x010..0x1F0`: reserved (`[u8; 480]`, zero-filled)
/// - `0x1F0..0x1F4`: `confirmation` (`u32`) — `0x4321_1234` (UNLOCKED) or `0x57B5_327F` (CONFIRMED)
/// - `0x1F4..0x200`: reserved (`[u8; 12]`, zero-filled)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc3xxBmhd {
    /// Boot Mode Index (`0x000`).
    pub bmi: u16,
    /// Boot Mode Header ID (`0x002`, must be [`BMHD_ID`] = `0xB359`).
    pub bmhdid: u16,
    /// User code start address (`0x004`, e.g., `0x8000_0000` or `0xA000_0000`);
    /// must match the linked ELF entry point (`_start`).
    pub stad: u32,
    /// IEEE 802.3 CRC-32 of `[bmi, bmhdid, stad]` (`0x008`).
    pub crcbmhd: u32,
    /// Bitwise inverted CRC-32 (`!crcbmhd`) (`0x00C`).
    pub crcbmhd_n: u32,
    /// Reserved padding (`0x010..0x1F0`).
    pub reserved0: [u8; 480],
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved1: [u8; 12],
}

impl Tc3xxBmhd {
    /// Construct a TC3xx BMHD with `CONFIRMATION_UNLOCKED` (`0x4321_1234`)
    /// and compile-time IEEE 802.3 CRC-32 + inverted CRC-32 fields.
    #[must_use]
    pub const fn new(bmi: u16, stad: u32) -> Self {
        Self::with_confirmation(bmi, stad, CONFIRMATION_UNLOCKED)
    }

    /// Construct a TC3xx BMHD with an explicit UCB confirmation word.
    #[must_use]
    pub const fn with_confirmation(bmi: u16, stad: u32, confirmation: u32) -> Self {
        let header = Self::header_bytes(bmi, BMHD_ID, stad);
        let crcbmhd = ieee802_3_crc32(&header);
        Self {
            bmi,
            bmhdid: BMHD_ID,
            stad,
            crcbmhd,
            crcbmhd_n: !crcbmhd,
            reserved0: [0u8; 480],
            confirmation,
            reserved1: [0u8; 12],
        }
    }

    /// Serialize the 8-byte CRC-covered header (`bmi`, `bmhdid`, `stad`) in little-endian order.
    #[must_use]
    pub const fn header_bytes(bmi: u16, bmhdid: u16, stad: u32) -> [u8; 8] {
        let b = bmi.to_le_bytes();
        let id = bmhdid.to_le_bytes();
        let st = stad.to_le_bytes();
        [b[0], b[1], id[0], id[1], st[0], st[1], st[2], st[3]]
    }

    /// Verify `bmhdid`, IEEE 802.3 `crcbmhd`, bitwise-inverted `crcbmhd_n`, and confirmation code.
    #[must_use]
    pub const fn verify(&self) -> bool {
        if self.bmhdid != BMHD_ID {
            return false;
        }
        let header = Self::header_bytes(self.bmi, self.bmhdid, self.stad);
        let expected_crc = ieee802_3_crc32(&header);
        self.crcbmhd == expected_crc
            && self.crcbmhd_n == !expected_crc
            && (self.confirmation == CONFIRMATION_UNLOCKED
                || self.confirmation == CONFIRMATION_CONFIRMED)
    }

    /// Serialize this BMHD into its exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; BMHD_SIZE] {
        let mut out = [0u8; BMHD_SIZE];
        let hdr = Self::header_bytes(self.bmi, self.bmhdid, self.stad);
        let crc = self.crcbmhd.to_le_bytes();
        let crc_n = self.crcbmhd_n.to_le_bytes();
        let conf = self.confirmation.to_le_bytes();

        let mut i = 0;
        while i < 8 {
            out[i] = hdr[i];
            i += 1;
        }
        out[8] = crc[0];
        out[9] = crc[1];
        out[10] = crc[2];
        out[11] = crc[3];
        out[12] = crc_n[0];
        out[13] = crc_n[1];
        out[14] = crc_n[2];
        out[15] = crc_n[3];

        let mut j = 0;
        while j < 480 {
            out[16 + j] = self.reserved0[j];
            j += 1;
        }
        out[0x1F0] = conf[0];
        out[0x1F1] = conf[1];
        out[0x1F2] = conf[2];
        out[0x1F3] = conf[3];

        let mut k = 0;
        while k < 12 {
            out[0x1F4 + k] = self.reserved1[k];
            k += 1;
        }
        out
    }
}

/// AURIX TC4xx (TC1.8) 512-byte DMU UCB Boot Mode Header (`UCB_RTC_BMHD0_ORIG` / `COPY`).
///
/// Byte layout per Infineon AURIX TC4Dx User Manual:
/// - `0x000..0x004`: `sal` (`u32`) — System Address of BMHD (`0xAE40_4800` ORIG / `0xAE40_5000` COPY)
/// - `0x004..0x006`: `bmi` (`u16`) — Boot Mode Index
/// - `0x006..0x008`: `bmhdid` (`u16`) — `0xB359`
/// - `0x008..0x00C`: `stad` (`u32`) — User code start address in PFLASH
/// - `0x00C..0x010`: `crcbmhd` (`u32`) — IEEE 802.3 CRC-32 over `0x000..0x00C`
/// - `0x010..0x014`: `crcbmhd_n` (`u32`) — bitwise inverse `!crcbmhd`
/// - `0x014..0x1F0`: reserved (`[u8; 476]`, zero-filled)
/// - `0x1F0..0x1F4`: `confirmation` (`u32`) — `0x4321_1234` (UNLOCKED) or `0x57B5_327F` (CONFIRMED)
/// - `0x1F4..0x200`: reserved (`[u8; 12]`, zero-filled)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc4xxBmhd {
    /// System Address of this BMHD in DMU UCB space (`0x000`).
    pub sal: u32,
    /// Boot Mode Index (`0x004`).
    pub bmi: u16,
    /// Boot Mode Header ID (`0x006`, must be [`BMHD_ID`] = `0xB359`).
    pub bmhdid: u16,
    /// User code start address (`0x008`, e.g., `0x8000_0000` or `0xA000_0000`);
    /// must match the linked ELF entry point (`_start`).
    pub stad: u32,
    /// IEEE 802.3 CRC-32 of `[sal, bmi, bmhdid, stad]` (`0x00C`).
    pub crcbmhd: u32,
    /// Bitwise inverted CRC-32 (`!crcbmhd`) (`0x010`).
    pub crcbmhd_n: u32,
    /// Reserved padding (`0x014..0x1F0`).
    pub reserved0: [u8; 476],
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved1: [u8; 12],
}

impl Tc4xxBmhd {
    /// Construct a TC4xx `BMHD0_ORIG` (`sal = 0xAE40_4800`) with
    /// `CONFIRMATION_UNLOCKED` (`0x4321_1234`).
    #[must_use]
    pub const fn new_orig(bmi: u16, stad: u32) -> Self {
        Self::new(TC4XX_UCB_BMHD0_ORIG, bmi, stad)
    }

    /// Construct a TC4xx `BMHD0_COPY` (`sal = 0xAE40_5000`) with
    /// `CONFIRMATION_UNLOCKED` (`0x4321_1234`).
    #[must_use]
    pub const fn new_copy(bmi: u16, stad: u32) -> Self {
        Self::new(TC4XX_UCB_BMHD0_COPY, bmi, stad)
    }

    /// Construct a TC4xx BMHD for an explicit DMU UCB `sal` address with
    /// `CONFIRMATION_UNLOCKED`.
    #[must_use]
    pub const fn new(sal: u32, bmi: u16, stad: u32) -> Self {
        Self::with_confirmation(sal, bmi, stad, CONFIRMATION_UNLOCKED)
    }

    /// Construct a TC4xx BMHD with explicit `sal` address and UCB confirmation word.
    #[must_use]
    pub const fn with_confirmation(sal: u32, bmi: u16, stad: u32, confirmation: u32) -> Self {
        let header = Self::header_bytes(sal, bmi, BMHD_ID, stad);
        let crcbmhd = ieee802_3_crc32(&header);
        Self {
            sal,
            bmi,
            bmhdid: BMHD_ID,
            stad,
            crcbmhd,
            crcbmhd_n: !crcbmhd,
            reserved0: [0u8; 476],
            confirmation,
            reserved1: [0u8; 12],
        }
    }

    /// Serialize the 12-byte CRC-covered header (`sal`, `bmi`, `bmhdid`, `stad`) in little-endian order.
    #[must_use]
    pub const fn header_bytes(sal: u32, bmi: u16, bmhdid: u16, stad: u32) -> [u8; 12] {
        let s = sal.to_le_bytes();
        let b = bmi.to_le_bytes();
        let id = bmhdid.to_le_bytes();
        let st = stad.to_le_bytes();
        [
            s[0], s[1], s[2], s[3], b[0], b[1], id[0], id[1], st[0], st[1], st[2], st[3],
        ]
    }

    /// Verify `bmhdid`, IEEE 802.3 `crcbmhd`, bitwise-inverted `crcbmhd_n`, and confirmation code.
    #[must_use]
    pub const fn verify(&self) -> bool {
        if self.bmhdid != BMHD_ID {
            return false;
        }
        let header = Self::header_bytes(self.sal, self.bmi, self.bmhdid, self.stad);
        let expected_crc = ieee802_3_crc32(&header);
        self.crcbmhd == expected_crc
            && self.crcbmhd_n == !expected_crc
            && (self.confirmation == CONFIRMATION_UNLOCKED
                || self.confirmation == CONFIRMATION_CONFIRMED)
    }

    /// Serialize this BMHD into its exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; BMHD_SIZE] {
        let mut out = [0u8; BMHD_SIZE];
        let hdr = Self::header_bytes(self.sal, self.bmi, self.bmhdid, self.stad);
        let crc = self.crcbmhd.to_le_bytes();
        let crc_n = self.crcbmhd_n.to_le_bytes();
        let conf = self.confirmation.to_le_bytes();

        let mut i = 0;
        while i < 12 {
            out[i] = hdr[i];
            i += 1;
        }
        out[12] = crc[0];
        out[13] = crc[1];
        out[14] = crc[2];
        out[15] = crc[3];
        out[16] = crc_n[0];
        out[17] = crc_n[1];
        out[18] = crc_n[2];
        out[19] = crc_n[3];

        let mut j = 0;
        while j < 476 {
            out[20 + j] = self.reserved0[j];
            j += 1;
        }
        out[0x1F0] = conf[0];
        out[0x1F1] = conf[1];
        out[0x1F2] = conf[2];
        out[0x1F3] = conf[3];

        let mut k = 0;
        while k < 12 {
            out[0x1F4 + k] = self.reserved1[k];
            k += 1;
        }
        out
    }
}

const _: () = assert!(core::mem::size_of::<Tc3xxBmhd>() == BMHD_SIZE);
const _: () = assert!(core::mem::size_of::<Tc4xxBmhd>() == BMHD_SIZE);

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn ieee802_3_crc32_standard_check_vector() {
        // Canonical IEEE 802.3 CRC-32 check value for ASCII "123456789".
        assert_eq!(ieee802_3_crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(ieee802_3_crc32(b""), 0x0000_0000);
    }

    #[test]
    fn tc3xx_bmhd_layout_and_crc_reference_vector() {
        assert_eq!(size_of::<Tc3xxBmhd>(), 512);
        assert_eq!(offset_of!(Tc3xxBmhd, bmi), 0x000);
        assert_eq!(offset_of!(Tc3xxBmhd, bmhdid), 0x002);
        assert_eq!(offset_of!(Tc3xxBmhd, stad), 0x004);
        assert_eq!(offset_of!(Tc3xxBmhd, crcbmhd), 0x008);
        assert_eq!(offset_of!(Tc3xxBmhd, crcbmhd_n), 0x00C);
        assert_eq!(offset_of!(Tc3xxBmhd, confirmation), 0x1F0);

        const BMHD: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        assert!(BMHD.verify());
        assert_eq!(BMHD.bmi, 0x00FE);
        assert_eq!(BMHD.bmhdid, 0xB359);
        assert_eq!(BMHD.stad, 0x8000_0000);
        assert_eq!(BMHD.confirmation, CONFIRMATION_UNLOCKED);

        // Reference IEEE 802.3 CRC-32 over [0xFE, 0x00, 0x59, 0xB3, 0x00, 0x00, 0x00, 0x80]
        assert_eq!(BMHD.crcbmhd, 0x1E9D_71CA);
        assert_eq!(BMHD.crcbmhd_n, 0xE162_8E35);
        assert_eq!(BMHD.crcbmhd ^ BMHD.crcbmhd_n, 0xFFFF_FFFF);

        let bytes = BMHD.to_bytes();
        assert_eq!(
            &bytes[0x000..0x008],
            &[0xFE, 0x00, 0x59, 0xB3, 0x00, 0x00, 0x00, 0x80]
        );
        assert_eq!(
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            BMHD.crcbmhd
        );
        assert_eq!(
            u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            BMHD.crcbmhd_n
        );
        assert_eq!(
            u32::from_le_bytes([bytes[0x1F0], bytes[0x1F1], bytes[0x1F2], bytes[0x1F3]]),
            CONFIRMATION_UNLOCKED
        );
    }

    #[test]
    fn tc4xx_bmhd_layout_and_crc_reference_vector() {
        assert_eq!(size_of::<Tc4xxBmhd>(), 512);
        assert_eq!(offset_of!(Tc4xxBmhd, sal), 0x000);
        assert_eq!(offset_of!(Tc4xxBmhd, bmi), 0x004);
        assert_eq!(offset_of!(Tc4xxBmhd, bmhdid), 0x006);
        assert_eq!(offset_of!(Tc4xxBmhd, stad), 0x008);
        assert_eq!(offset_of!(Tc4xxBmhd, crcbmhd), 0x00C);
        assert_eq!(offset_of!(Tc4xxBmhd, crcbmhd_n), 0x010);
        assert_eq!(offset_of!(Tc4xxBmhd, confirmation), 0x1F0);

        const BMHD_ORIG: Tc4xxBmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        assert!(BMHD_ORIG.verify());
        assert_eq!(BMHD_ORIG.sal, TC4XX_UCB_BMHD0_ORIG);
        assert_eq!(BMHD_ORIG.bmi, 0x000F);
        assert_eq!(BMHD_ORIG.bmhdid, 0xB359);
        assert_eq!(BMHD_ORIG.stad, 0x8000_0000);
        assert_eq!(BMHD_ORIG.confirmation, CONFIRMATION_UNLOCKED);

        // Reference IEEE 802.3 CRC-32 over [0x00, 0x48, 0x40, 0xAE, 0x0F, 0x00, 0x59, 0xB3, 0x00, 0x00, 0x00, 0x80]
        assert_eq!(BMHD_ORIG.crcbmhd, 0xEDFC_DA6C);
        assert_eq!(BMHD_ORIG.crcbmhd_n, 0x1203_2593);
        assert_eq!(BMHD_ORIG.crcbmhd ^ BMHD_ORIG.crcbmhd_n, 0xFFFF_FFFF);

        let bytes = BMHD_ORIG.to_bytes();
        assert_eq!(
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            TC4XX_UCB_BMHD0_ORIG
        );
        assert_eq!(
            u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            BMHD_ORIG.crcbmhd
        );
        assert_eq!(
            u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            BMHD_ORIG.crcbmhd_n
        );
        assert_eq!(
            u32::from_le_bytes([bytes[0x1F0], bytes[0x1F1], bytes[0x1F2], bytes[0x1F3]]),
            CONFIRMATION_UNLOCKED
        );

        const BMHD_COPY: Tc4xxBmhd = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0xA000_0000);
        assert!(BMHD_COPY.verify());
        assert_eq!(BMHD_COPY.sal, TC4XX_UCB_BMHD0_COPY);
        assert_ne!(BMHD_COPY.crcbmhd, BMHD_ORIG.crcbmhd);
    }

    #[test]
    fn verify_rejects_corrupted_crc_and_confirmation() {
        let mut tc3 =
            Tc3xxBmhd::with_confirmation(BMI_TC3XX_DEFAULT, 0x8000_0000, CONFIRMATION_CONFIRMED);
        assert!(tc3.verify());
        tc3.crcbmhd ^= 1;
        assert!(!tc3.verify());

        let mut tc4 = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        tc4.crcbmhd_n ^= 1;
        assert!(!tc4.verify());

        let mut bad_conf = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        bad_conf.confirmation = 0xDEAD_BEEF;
        assert!(!bad_conf.verify());
    }
}
