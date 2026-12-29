//! Compile-time User Configuration Block (UCB) generators for Infineon AURIX
//! TC3xx (TC1.6.2) and AURIX TC4xx (TC1.8):
//! - `UCB_SWAP_ORIG` / `UCB_SWAP_COPY` (A/B SOTA bank swap configuration)
//! - `UCB_PFLASH_ORIG` / `UCB_PFLASH_COPY` (Program Flash sector & read protection)
//! - `UCB_DFLASH_ORIG` / `UCB_DFLASH_COPY` (Data Flash / HSM protection)
//! - `UCB_DBG_ORIG` / `UCB_DBG_COPY` (On-Chip Debug interface protection)
//!
//! All constructors default to unlocked development states
//! (`CONFIRMATION_UNLOCKED`, debug unlocked, no write/read protection lockout).
//! Transitioning a UCB to `CONFIRMATION_CONFIRMED` or enabling debug lock
//! requires explicit opt-in APIs (`confirm_production`, `with_debug_lock_and_password`).

use crate::{BMHD_SIZE, CONFIRMATION_CONFIRMED, CONFIRMATION_UNLOCKED, ieee802_3_crc32};

/// Size in bytes of a single AURIX UCB image (`512` bytes / `0x200`).
pub const UCB_SIZE: usize = BMHD_SIZE;

// ---------------------------------------------------------------------------
// AURIX TC3xx UCB silicon base addresses (DFLASH0_UCB @ 0xAF40_0000)
// ---------------------------------------------------------------------------

/// AURIX TC3xx `UCB_PFLASH_ORIG` (UCB16) base address (`0xAF40_2000`).
pub const TC3XX_UCB_PFLASH_ORIG: u32 = 0xAF40_2000;
/// AURIX TC3xx `UCB_DFLASH_ORIG` (UCB17) base address (`0xAF40_2200`).
pub const TC3XX_UCB_DFLASH_ORIG: u32 = 0xAF40_2200;
/// AURIX TC3xx `UCB_DBG_ORIG` (UCB18) base address (`0xAF40_2400`).
pub const TC3XX_UCB_DBG_ORIG: u32 = 0xAF40_2400;
/// AURIX TC3xx `UCB_SWAP_ORIG` (UCB23) base address (`0xAF40_2E00`).
pub const TC3XX_UCB_SWAP_ORIG: u32 = 0xAF40_2E00;

/// AURIX TC3xx `UCB_PFLASH_COPY` (UCB24) base address (`0xAF40_3000`).
pub const TC3XX_UCB_PFLASH_COPY: u32 = 0xAF40_3000;
/// AURIX TC3xx `UCB_DFLASH_COPY` (UCB25) base address (`0xAF40_3200`).
pub const TC3XX_UCB_DFLASH_COPY: u32 = 0xAF40_3200;
/// AURIX TC3xx `UCB_DBG_COPY` (UCB26) base address (`0xAF40_3400`).
pub const TC3XX_UCB_DBG_COPY: u32 = 0xAF40_3400;
/// AURIX TC3xx `UCB_SWAP_COPY` (UCB31) base address (`0xAF40_3E00`).
pub const TC3XX_UCB_SWAP_COPY: u32 = 0xAF40_3E00;

// ---------------------------------------------------------------------------
// AURIX TC4xx (TC4Dx) DMU UCB silicon base addresses (DMU UCB @ 0xAE40_0000)
// ---------------------------------------------------------------------------

/// AURIX TC4xx `UCB_SWAP_ORIG` base address (`0xAE40_2000`).
pub const TC4XX_UCB_SWAP_ORIG: u32 = 0xAE40_2000;
/// AURIX TC4xx `UCB_SWAP_COPY` base address (`0xAE40_2800`).
pub const TC4XX_UCB_SWAP_COPY: u32 = 0xAE40_2800;
/// AURIX TC4xx `UCB_PFLASH_ORIG` base address (`0xAE40_5800`).
pub const TC4XX_UCB_PFLASH_ORIG: u32 = 0xAE40_5800;
/// AURIX TC4xx `UCB_PFLASH_COPY` base address (`0xAE40_6000`).
pub const TC4XX_UCB_PFLASH_COPY: u32 = 0xAE40_6000;
/// AURIX TC4xx `UCB_DFLASH_ORIG` base address (`0xAE40_6800`).
pub const TC4XX_UCB_DFLASH_ORIG: u32 = 0xAE40_6800;
/// AURIX TC4xx `UCB_DFLASH_COPY` base address (`0xAE40_7000`).
pub const TC4XX_UCB_DFLASH_COPY: u32 = 0xAE40_7000;
/// AURIX TC4xx `UCB_DBG_ORIG` base address (`0xAE40_7800`).
pub const TC4XX_UCB_DBG_ORIG: u32 = 0xAE40_7800;
/// AURIX TC4xx `UCB_DBG_COPY` base address (`0xAE40_8000`).
pub const TC4XX_UCB_DBG_COPY: u32 = 0xAE40_8000;

/// Number of 16-byte swap marker slots in `UCB_SWAP` (`16` entries = `256` bytes).
pub const UCB_SWAP_ENTRY_COUNT: usize = 16;

/// `UCB_SWAP` `MARKERL` value selecting Standard Address Map (Bank A).
pub const SWAP_MARKER_BANK_A: u32 = 0x0000_0055;

/// `UCB_SWAP` `MARKERL` value selecting Alternate Address Map (Bank B).
pub const SWAP_MARKER_BANK_B: u32 = 0x0000_00AA;

/// `PROCONDBG.OCDSDIS` bit mask (bit 0: `1` = debug interface locked).
pub const PROCONDBG_OCDSDIS_BIT: u32 = 1 << 0;

/// `PROCONP` / `PROCOND` global read-protection bit (`RPRO`, bit 15).
pub const PROCON_RPRO_BIT: u32 = 1 << 15;

/// `PROCOND` Data Flash 0 write-protection enable bit (bit 0).
pub const PROCOND_DFLASH0_WPRO_BIT: u32 = 1 << 0;

/// `PROCOND` Data Flash 1 / HSM write-protection enable bit (bit 1).
pub const PROCOND_DFLASH1_WPRO_BIT: u32 = 1 << 1;

/// Typed UCB confirmation state.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UcbConfirmation {
    /// Unlocked development state (`0x4321_1234`), erasable and reprogrammable.
    Unlocked = CONFIRMATION_UNLOCKED,
    /// Confirmed production state (`0x57B5_327F`), write-protected by UCB password.
    Confirmed = CONFIRMATION_CONFIRMED,
}

impl UcbConfirmation {
    /// Return the raw 32-bit confirmation word.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Decode a raw 32-bit confirmation word if it matches `UNLOCKED` or `CONFIRMED`.
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            CONFIRMATION_UNLOCKED => Some(Self::Unlocked),
            CONFIRMATION_CONFIRMED => Some(Self::Confirmed),
            _ => None,
        }
    }
}

/// Active program flash bank selected by AURIX SOTA `UCB_SWAP`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapBank {
    /// Standard address map (Bank A, `MARKERL = 0x0000_0055`).
    BankA = SWAP_MARKER_BANK_A,
    /// Alternate address map (Bank B, `MARKERL = 0x0000_00AA`).
    BankB = SWAP_MARKER_BANK_B,
}

impl SwapBank {
    /// Return the `UCB_SWAP` `MARKERL` encoding for this bank.
    #[must_use]
    pub const fn marker(self) -> u32 {
        self as u32
    }

    /// Return the opposite bank (`BankA <-> BankB`).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::BankA => Self::BankB,
            Self::BankB => Self::BankA,
        }
    }

    /// Decode a raw `MARKERL` value into a [`SwapBank`].
    #[must_use]
    pub const fn from_marker(raw: u32) -> Option<Self> {
        match raw {
            SWAP_MARKER_BANK_A => Some(Self::BankA),
            SWAP_MARKER_BANK_B => Some(Self::BankB),
            _ => None,
        }
    }
}

/// Return `true` if the 256-bit UCB password is non-zero.
#[must_use]
pub const fn is_password_nonzero(pw: &[u32; 8]) -> bool {
    let mut i = 0;
    while i < 8 {
        if pw[i] != 0 {
            return true;
        }
        i += 1;
    }
    false
}

/// Compute the IEEE 802.3 CRC-32 over a fixed slice of 32-bit little-endian words.
#[must_use]
pub const fn crc32_u32_words<const N: usize>(words: &[u32; N]) -> u32 {
    // Compute byte-by-byte using the same reflected polynomial as `ieee802_3_crc32`.
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut i = 0;
    while i < N {
        let bytes = words[i].to_le_bytes();
        let mut b = 0;
        while b < 4 {
            crc ^= bytes[b] as u32;
            let mut bit = 0;
            while bit < 8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
                bit += 1;
            }
            b += 1;
        }
        i += 1;
    }
    !crc
}

/// Single 16-byte entry in an AURIX `UCB_SWAP` marker table.
///
/// Layout per Infineon AURIX SOTA specification:
/// - `0x00..0x04`: `markerl` (`0x55` = Bank A, `0xAA` = Bank B)
/// - `0x04..0x08`: `markerh` (absolute address of `markerl` in UCB memory)
/// - `0x08..0x0C`: `confirmationl` (`CONFIRMATION_UNLOCKED` or `CONFIRMATION_CONFIRMED`)
/// - `0x0C..0x10`: `confirmationh` (absolute address of `confirmationl` in UCB memory)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapMarkerEntry {
    /// Swap bank marker (`SWAP_MARKER_BANK_A` or `SWAP_MARKER_BANK_B`).
    pub markerl: u32,
    /// Absolute address of `markerl` inside `UCB_SWAP_ORIG` or `UCB_SWAP_COPY`.
    pub markerh: u32,
    /// Entry confirmation word (`CONFIRMATION_UNLOCKED` or `CONFIRMATION_CONFIRMED`).
    pub confirmationl: u32,
    /// Absolute address of `confirmationl` (`markerh + 8`).
    pub confirmationh: u32,
}

impl SwapMarkerEntry {
    /// An empty/unused swap marker slot (all zeroes).
    pub const EMPTY: Self = Self {
        markerl: 0,
        markerh: 0,
        confirmationl: 0,
        confirmationh: 0,
    };

    /// Construct a swap marker entry for `bank` at slot `index` (`0..16`) inside
    /// the UCB block starting at `ucb_base`.
    ///
    /// # Panics
    /// Panics if `index >= UCB_SWAP_ENTRY_COUNT` (`16`).
    #[must_use]
    pub const fn new(
        ucb_base: u32,
        index: usize,
        bank: SwapBank,
        confirmation: UcbConfirmation,
    ) -> Self {
        assert!(
            index < UCB_SWAP_ENTRY_COUNT,
            "UCB_SWAP entry index must be in 0..16"
        );
        let entry_addr = ucb_base.wrapping_add((index as u32) * 16);
        Self {
            markerl: bank.marker(),
            markerh: entry_addr,
            confirmationl: confirmation.as_u32(),
            confirmationh: entry_addr.wrapping_add(8),
        }
    }

    /// Return `true` if this entry is unused (all words zero).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.markerl == 0 && self.markerh == 0 && self.confirmationl == 0 && self.confirmationh == 0
    }

    /// Verify that this entry has a valid bank marker, valid confirmation code,
    /// and matching address tags for `ucb_base` at slot `index`.
    #[must_use]
    pub const fn verify(&self, ucb_base: u32, index: usize) -> bool {
        if index >= UCB_SWAP_ENTRY_COUNT {
            return false;
        }
        let expected_addr = ucb_base.wrapping_add((index as u32) * 16);
        SwapBank::from_marker(self.markerl).is_some()
            && self.markerh == expected_addr
            && UcbConfirmation::from_u32(self.confirmationl).is_some()
            && self.confirmationh == expected_addr.wrapping_add(8)
    }
}

const fn swap_entries_crc(
    sal: u32,
    entries: &[SwapMarkerEntry; UCB_SWAP_ENTRY_COUNT],
    pw: &[u32; 8],
) -> u32 {
    let mut words = [0u32; 1 + UCB_SWAP_ENTRY_COUNT * 4 + 8];
    words[0] = sal;
    let mut i = 0;
    while i < UCB_SWAP_ENTRY_COUNT {
        let base = 1 + i * 4;
        words[base] = entries[i].markerl;
        words[base + 1] = entries[i].markerh;
        words[base + 2] = entries[i].confirmationl;
        words[base + 3] = entries[i].confirmationh;
        i += 1;
    }
    let mut p = 0;
    while p < 8 {
        words[1 + UCB_SWAP_ENTRY_COUNT * 4 + p] = pw[p];
        p += 1;
    }
    crc32_u32_words(&words)
}

const fn write_u32_le(buf: &mut [u8; UCB_SIZE], offset: usize, val: u32) {
    let le = val.to_le_bytes();
    buf[offset] = le[0];
    buf[offset + 1] = le[1];
    buf[offset + 2] = le[2];
    buf[offset + 3] = le[3];
}

// ---------------------------------------------------------------------------
// UCB_SWAP (TC3xx & TC4xx)
// ---------------------------------------------------------------------------

/// AURIX TC3xx 512-byte `UCB_SWAP_ORIG` / `UCB_SWAP_COPY` image.
///
/// Byte layout:
/// - `0x000..0x100`: `entries` (`[SwapMarkerEntry; 16]`)
/// - `0x100..0x120`: `pw` (`[u32; 8]`, 256-bit UCB password)
/// - `0x120..0x1E8`: `reserved0` (`[u8; 200]`)
/// - `0x1E8..0x1EC`: `crc` (`u32`, IEEE 802.3 CRC-32 over `[0, entries, pw]`)
/// - `0x1EC..0x1F0`: `crc_n` (`u32`, `!crc`)
/// - `0x1F0..0x1F4`: `confirmation` (`u32`, defaults to `CONFIRMATION_UNLOCKED`)
/// - `0x1F4..0x200`: `reserved1` (`[u8; 12]`)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc3xxUcbSwap {
    /// Sixteen 16-byte swap marker slots (`0x000..0x100`).
    pub entries: [SwapMarkerEntry; UCB_SWAP_ENTRY_COUNT],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// Reserved padding (`0x120..0x1E8`).
    pub reserved0: [u8; 200],
    /// IEEE 802.3 CRC-32 over swap entries and password (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`!crc`) (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved1: [u8; 12],
}

impl Tc3xxUcbSwap {
    /// Construct an unlocked development `UCB_SWAP_ORIG` (`0xAF40_2E00`)
    /// selecting `bank` in entry 0.
    #[must_use]
    pub const fn new_orig(bank: SwapBank) -> Self {
        Self::new_at(TC3XX_UCB_SWAP_ORIG, bank)
    }

    /// Construct an unlocked development `UCB_SWAP_COPY` (`0xAF40_3E00`)
    /// selecting `bank` in entry 0.
    #[must_use]
    pub const fn new_copy(bank: SwapBank) -> Self {
        Self::new_at(TC3XX_UCB_SWAP_COPY, bank)
    }

    /// Construct an unlocked `UCB_SWAP` image at an explicit base address.
    #[must_use]
    pub const fn new_at(ucb_base: u32, bank: SwapBank) -> Self {
        let mut entries = [SwapMarkerEntry::EMPTY; UCB_SWAP_ENTRY_COUNT];
        entries[0] = SwapMarkerEntry::new(ucb_base, 0, bank, UcbConfirmation::Unlocked);
        let pw = [0u32; 8];
        let crc = swap_entries_crc(0, &entries, &pw);
        Self {
            entries,
            pw,
            reserved0: [0u8; 200],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved1: [0u8; 12],
        }
    }

    /// Attach a 256-bit password and recompute the CRC-32 fields.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = swap_entries_crc(0, &self.entries, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// Also confirms active marker entry 0. Callers must supply a non-zero
    /// password via [`Self::with_password`] before calling this method.
    ///
    /// # Panics
    /// Panics at compile time or runtime if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm UCB_SWAP with an all-zero password"
        );
        self.entries[0].confirmationl = CONFIRMATION_CONFIRMED;
        self.confirmation = CONFIRMATION_CONFIRMED;
        let crc = swap_entries_crc(0, &self.entries, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and active entry 0
    /// against `ucb_base`.
    #[must_use]
    pub const fn verify(&self, ucb_base: u32) -> bool {
        let expected_crc = swap_entries_crc(0, &self.entries, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        self.entries[0].verify(ucb_base, 0)
    }

    /// Verify that this UCB is valid and remains in the unlocked development state.
    #[must_use]
    pub const fn verify_dev_safe(&self, ucb_base: u32) -> bool {
        self.verify(ucb_base) && self.confirmation == CONFIRMATION_UNLOCKED
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        let mut i = 0;
        while i < UCB_SWAP_ENTRY_COUNT {
            let off = i * 16;
            write_u32_le(&mut out, off, self.entries[i].markerl);
            write_u32_le(&mut out, off + 4, self.entries[i].markerh);
            write_u32_le(&mut out, off + 8, self.entries[i].confirmationl);
            write_u32_le(&mut out, off + 12, self.entries[i].confirmationh);
            i += 1;
        }
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

/// AURIX TC4xx (TC1.8) 512-byte DMU `UCB_SWAP_ORIG` / `UCB_SWAP_COPY` image.
///
/// Includes `sal` (System Address of this UCB block) in the CRC coverage, matching
/// TC4Dx DMU UCB address-binding semantics.
///
/// Byte layout:
/// - `0x000..0x100`: `entries` (`[SwapMarkerEntry; 16]`)
/// - `0x100..0x120`: `pw` (`[u32; 8]`)
/// - `0x120..0x124`: `sal` (`u32`, DMU UCB system address)
/// - `0x124..0x1E8`: `reserved0` (`[u8; 196]`)
/// - `0x1E8..0x1EC`: `crc` (`u32`, IEEE 802.3 CRC-32 over `[sal, entries, pw]`)
/// - `0x1EC..0x1F0`: `crc_n` (`u32`, `!crc`)
/// - `0x1F0..0x1F4`: `confirmation` (`u32`, defaults to `CONFIRMATION_UNLOCKED`)
/// - `0x1F4..0x200`: `reserved1` (`[u8; 12]`)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc4xxUcbSwap {
    /// Sixteen 16-byte swap marker slots (`0x000..0x100`).
    pub entries: [SwapMarkerEntry; UCB_SWAP_ENTRY_COUNT],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// System Address of this UCB block in TC4xx DMU UCB space (`0x120`).
    pub sal: u32,
    /// Reserved padding (`0x124..0x1E8`).
    pub reserved0: [u8; 196],
    /// IEEE 802.3 CRC-32 over `[sal, entries, pw]` (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`!crc`) (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved1: [u8; 12],
}

impl Tc4xxUcbSwap {
    /// Construct an unlocked development TC4xx `UCB_SWAP_ORIG` (`0xAE40_2000`).
    #[must_use]
    pub const fn new_orig(bank: SwapBank) -> Self {
        Self::new_at(TC4XX_UCB_SWAP_ORIG, bank)
    }

    /// Construct an unlocked development TC4xx `UCB_SWAP_COPY` (`0xAE40_2800`).
    #[must_use]
    pub const fn new_copy(bank: SwapBank) -> Self {
        Self::new_at(TC4XX_UCB_SWAP_COPY, bank)
    }

    /// Construct an unlocked TC4xx `UCB_SWAP` image at an explicit `sal` address.
    #[must_use]
    pub const fn new_at(sal: u32, bank: SwapBank) -> Self {
        let mut entries = [SwapMarkerEntry::EMPTY; UCB_SWAP_ENTRY_COUNT];
        entries[0] = SwapMarkerEntry::new(sal, 0, bank, UcbConfirmation::Unlocked);
        let pw = [0u32; 8];
        let crc = swap_entries_crc(sal, &entries, &pw);
        Self {
            entries,
            pw,
            sal,
            reserved0: [0u8; 196],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved1: [0u8; 12],
        }
    }

    /// Attach a 256-bit password and recompute the CRC-32 fields.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = swap_entries_crc(self.sal, &self.entries, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm TC4xx UCB_SWAP with an all-zero password"
        );
        self.entries[0].confirmationl = CONFIRMATION_CONFIRMED;
        self.confirmation = CONFIRMATION_CONFIRMED;
        let crc = swap_entries_crc(self.sal, &self.entries, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Verify `sal`, CRC-32, inverted CRC-32, confirmation code, and active entry 0.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = swap_entries_crc(self.sal, &self.entries, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        self.entries[0].verify(self.sal, 0)
    }

    /// Verify that this UCB is valid and remains in the unlocked development state.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify() && self.confirmation == CONFIRMATION_UNLOCKED
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        let mut i = 0;
        while i < UCB_SWAP_ENTRY_COUNT {
            let off = i * 16;
            write_u32_le(&mut out, off, self.entries[i].markerl);
            write_u32_le(&mut out, off + 4, self.entries[i].markerh);
            write_u32_le(&mut out, off + 8, self.entries[i].confirmationl);
            write_u32_le(&mut out, off + 12, self.entries[i].confirmationh);
            i += 1;
        }
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x120, self.sal);
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

// ---------------------------------------------------------------------------
// UCB_PFLASH (TC3xx & TC4xx)
// ---------------------------------------------------------------------------

const fn pflash_crc(
    sal: u32,
    proconp: &[u32; 6],
    proconotp: u32,
    proconwop: u32,
    pw: &[u32; 8],
) -> u32 {
    let words = [
        sal, proconp[0], proconp[1], proconp[2], proconp[3], proconp[4], proconp[5], proconotp,
        proconwop, pw[0], pw[1], pw[2], pw[3], pw[4], pw[5], pw[6], pw[7],
    ];
    crc32_u32_words(&words)
}

const fn pflash_has_protection(proconp: &[u32; 6], proconotp: u32, proconwop: u32) -> bool {
    (proconp[0]
        | proconp[1]
        | proconp[2]
        | proconp[3]
        | proconp[4]
        | proconp[5]
        | proconotp
        | proconwop)
        != 0
}

/// AURIX TC3xx 512-byte `UCB_PFLASH_ORIG` / `UCB_PFLASH_COPY` image.
///
/// Byte layout:
/// - `0x000..0x018`: `proconp` (`[u32; 6]`, PFLASH0..5 write-protection masks)
/// - `0x018..0x01C`: `proconotp` (`u32`, OTP / global read-protection flags)
/// - `0x01C..0x020`: `proconwop` (`u32`, Write-Once Protection flags)
/// - `0x020..0x100`: `reserved0` (`[u8; 224]`)
/// - `0x100..0x120`: `pw` (`[u32; 8]`, 256-bit UCB password)
/// - `0x120..0x1E8`: `reserved1` (`[u8; 200]`)
/// - `0x1E8..0x1EC`: `crc` (`u32`, IEEE 802.3 CRC-32)
/// - `0x1EC..0x1F0`: `crc_n` (`u32`, `!crc`)
/// - `0x1F0..0x1F4`: `confirmation` (`u32`, defaults to `CONFIRMATION_UNLOCKED`)
/// - `0x1F4..0x200`: `reserved2` (`[u8; 12]`)
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc3xxUcbPflash {
    /// PFLASH0..PFLASH5 sector write-protection masks (`0x000..0x018`).
    pub proconp: [u32; 6],
    /// OTP / global read-protection flags (`0x018`).
    pub proconotp: u32,
    /// Write-Once Protection flags (`0x01C`).
    pub proconwop: u32,
    /// Reserved padding (`0x020..0x100`).
    pub reserved0: [u8; 224],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// Reserved padding (`0x120..0x1E8`).
    pub reserved1: [u8; 200],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc3xxUcbPflash {
    /// Construct an unlocked development `UCB_PFLASH` with all protection disabled.
    #[must_use]
    pub const fn new_unlocked() -> Self {
        let proconp = [0u32; 6];
        let pw = [0u32; 8];
        let crc = pflash_crc(0, &proconp, 0, 0, &pw);
        Self {
            proconp,
            proconotp: 0,
            proconwop: 0,
            reserved0: [0u8; 224],
            pw,
            reserved1: [0u8; 200],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Set the sector write-protection mask for `bank` (`0..6`).
    ///
    /// # Panics
    /// Panics if `bank >= 6`.
    #[must_use]
    pub const fn with_bank_write_protect(mut self, bank: usize, sector_mask: u32) -> Self {
        assert!(bank < 6, "TC3xx PFLASH bank index must be in 0..6");
        self.proconp[bank] = sector_mask;
        let crc = pflash_crc(0, &self.proconp, self.proconotp, self.proconwop, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set global read protection (`RPRO`) and OTP flags.
    #[must_use]
    pub const fn with_otp_flags(mut self, proconotp: u32) -> Self {
        self.proconotp = proconotp;
        let crc = pflash_crc(0, &self.proconp, self.proconotp, self.proconwop, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set Write-Once Protection (`WOP`) flags.
    #[must_use]
    pub const fn with_wop_flags(mut self, proconwop: u32) -> Self {
        self.proconwop = proconwop;
        let crc = pflash_crc(0, &self.proconp, self.proconotp, self.proconwop, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set the 256-bit UCB password.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = pflash_crc(0, &self.proconp, self.proconotp, self.proconwop, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if protection is enabled with an all-zero password.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm UCB_PFLASH with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and lockout safety.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = pflash_crc(0, &self.proconp, self.proconotp, self.proconwop, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid and remains unlocked with no active lockout.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify()
            && self.confirmation == CONFIRMATION_UNLOCKED
            && !pflash_has_protection(&self.proconp, self.proconotp, self.proconwop)
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        let mut i = 0;
        while i < 6 {
            write_u32_le(&mut out, i * 4, self.proconp[i]);
            i += 1;
        }
        write_u32_le(&mut out, 0x018, self.proconotp);
        write_u32_le(&mut out, 0x01C, self.proconwop);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

/// AURIX TC4xx (TC1.8) 512-byte DMU `UCB_PFLASH_ORIG` / `UCB_PFLASH_COPY` image.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc4xxUcbPflash {
    /// PFLASH bank sector write-protection masks (`0x000..0x018`).
    pub proconp: [u32; 6],
    /// OTP / global read-protection flags (`0x018`).
    pub proconotp: u32,
    /// Write-Once Protection flags (`0x01C`).
    pub proconwop: u32,
    /// Reserved padding (`0x020..0x100`).
    pub reserved0: [u8; 224],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// System Address of this UCB block in TC4xx DMU UCB space (`0x120`).
    pub sal: u32,
    /// Reserved padding (`0x124..0x1E8`).
    pub reserved1: [u8; 196],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc4xxUcbPflash {
    /// Construct an unlocked TC4xx `UCB_PFLASH_ORIG` (`0xAE40_5800`).
    #[must_use]
    pub const fn new_orig() -> Self {
        Self::new_at(TC4XX_UCB_PFLASH_ORIG)
    }

    /// Construct an unlocked TC4xx `UCB_PFLASH_COPY` (`0xAE40_6000`).
    #[must_use]
    pub const fn new_copy() -> Self {
        Self::new_at(TC4XX_UCB_PFLASH_COPY)
    }

    /// Construct an unlocked TC4xx `UCB_PFLASH` at an explicit `sal` address.
    #[must_use]
    pub const fn new_at(sal: u32) -> Self {
        let proconp = [0u32; 6];
        let pw = [0u32; 8];
        let crc = pflash_crc(sal, &proconp, 0, 0, &pw);
        Self {
            proconp,
            proconotp: 0,
            proconwop: 0,
            reserved0: [0u8; 224],
            pw,
            sal,
            reserved1: [0u8; 196],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Set the sector write-protection mask for `bank` (`0..6`).
    ///
    /// # Panics
    /// Panics if `bank >= 6`.
    #[must_use]
    pub const fn with_bank_write_protect(mut self, bank: usize, sector_mask: u32) -> Self {
        assert!(bank < 6, "TC4xx PFLASH bank index must be in 0..6");
        self.proconp[bank] = sector_mask;
        let crc = pflash_crc(
            self.sal,
            &self.proconp,
            self.proconotp,
            self.proconwop,
            &self.pw,
        );
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set the 256-bit UCB password.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = pflash_crc(
            self.sal,
            &self.proconp,
            self.proconotp,
            self.proconwop,
            &self.pw,
        );
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm TC4xx UCB_PFLASH with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and lockout safety.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = pflash_crc(
            self.sal,
            &self.proconp,
            self.proconotp,
            self.proconwop,
            &self.pw,
        );
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid and remains unlocked with no active lockout.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify()
            && self.confirmation == CONFIRMATION_UNLOCKED
            && !pflash_has_protection(&self.proconp, self.proconotp, self.proconwop)
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        let mut i = 0;
        while i < 6 {
            write_u32_le(&mut out, i * 4, self.proconp[i]);
            i += 1;
        }
        write_u32_le(&mut out, 0x018, self.proconotp);
        write_u32_le(&mut out, 0x01C, self.proconwop);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x120, self.sal);
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

// ---------------------------------------------------------------------------
// UCB_DFLASH (TC3xx & TC4xx)
// ---------------------------------------------------------------------------

const fn dflash_crc(sal: u32, procond: u32, proconhsmcfg: u32, pw: &[u32; 8]) -> u32 {
    let words = [
        sal,
        procond,
        proconhsmcfg,
        pw[0],
        pw[1],
        pw[2],
        pw[3],
        pw[4],
        pw[5],
        pw[6],
        pw[7],
    ];
    crc32_u32_words(&words)
}

/// AURIX TC3xx 512-byte `UCB_DFLASH_ORIG` / `UCB_DFLASH_COPY` image.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc3xxUcbDflash {
    /// Data Flash write/read protection flags (`PROCOND`, `0x000`).
    pub procond: u32,
    /// HSM / DFLASH1 exclusivity configuration (`PROCONHSMCFG`, `0x004`).
    pub proconhsmcfg: u32,
    /// Reserved padding (`0x008..0x100`).
    pub reserved0: [u8; 248],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// Reserved padding (`0x120..0x1E8`).
    pub reserved1: [u8; 200],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc3xxUcbDflash {
    /// Construct an unlocked development `UCB_DFLASH` with protection disabled.
    #[must_use]
    pub const fn new_unlocked() -> Self {
        let pw = [0u32; 8];
        let crc = dflash_crc(0, 0, 0, &pw);
        Self {
            procond: 0,
            proconhsmcfg: 0,
            reserved0: [0u8; 248],
            pw,
            reserved1: [0u8; 200],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Set `PROCOND` Data Flash protection flags.
    #[must_use]
    pub const fn with_procond(mut self, procond: u32) -> Self {
        self.procond = procond;
        let crc = dflash_crc(0, self.procond, self.proconhsmcfg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set `PROCONHSMCFG` DFLASH1 / HSM configuration flags.
    #[must_use]
    pub const fn with_hsm_cfg(mut self, proconhsmcfg: u32) -> Self {
        self.proconhsmcfg = proconhsmcfg;
        let crc = dflash_crc(0, self.procond, self.proconhsmcfg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set the 256-bit UCB password.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = dflash_crc(0, self.procond, self.proconhsmcfg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm UCB_DFLASH with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and lockout safety.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = dflash_crc(0, self.procond, self.proconhsmcfg, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid and remains unlocked with no active lockout.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify()
            && self.confirmation == CONFIRMATION_UNLOCKED
            && self.procond == 0
            && self.proconhsmcfg == 0
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        write_u32_le(&mut out, 0x000, self.procond);
        write_u32_le(&mut out, 0x004, self.proconhsmcfg);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

/// AURIX TC4xx (TC1.8) 512-byte DMU `UCB_DFLASH_ORIG` / `UCB_DFLASH_COPY` image.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc4xxUcbDflash {
    /// Data Flash write/read protection flags (`PROCOND`, `0x000`).
    pub procond: u32,
    /// HSM / DFLASH1 exclusivity configuration (`PROCONHSMCFG`, `0x004`).
    pub proconhsmcfg: u32,
    /// Reserved padding (`0x008..0x100`).
    pub reserved0: [u8; 248],
    /// 256-bit UCB protection password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// System Address of this UCB block in TC4xx DMU UCB space (`0x120`).
    pub sal: u32,
    /// Reserved padding (`0x124..0x1E8`).
    pub reserved1: [u8; 196],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc4xxUcbDflash {
    /// Construct an unlocked TC4xx `UCB_DFLASH_ORIG` (`0xAE40_6800`).
    #[must_use]
    pub const fn new_orig() -> Self {
        Self::new_at(TC4XX_UCB_DFLASH_ORIG)
    }

    /// Construct an unlocked TC4xx `UCB_DFLASH_COPY` (`0xAE40_7000`).
    #[must_use]
    pub const fn new_copy() -> Self {
        Self::new_at(TC4XX_UCB_DFLASH_COPY)
    }

    /// Construct an unlocked TC4xx `UCB_DFLASH` at an explicit `sal` address.
    #[must_use]
    pub const fn new_at(sal: u32) -> Self {
        let pw = [0u32; 8];
        let crc = dflash_crc(sal, 0, 0, &pw);
        Self {
            procond: 0,
            proconhsmcfg: 0,
            reserved0: [0u8; 248],
            pw,
            sal,
            reserved1: [0u8; 196],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Set `PROCOND` Data Flash protection flags.
    #[must_use]
    pub const fn with_procond(mut self, procond: u32) -> Self {
        self.procond = procond;
        let crc = dflash_crc(self.sal, self.procond, self.proconhsmcfg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Set the 256-bit UCB password.
    #[must_use]
    pub const fn with_password(mut self, pw: [u32; 8]) -> Self {
        self.pw = pw;
        let crc = dflash_crc(self.sal, self.procond, self.proconhsmcfg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm TC4xx UCB_DFLASH with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and lockout safety.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = dflash_crc(self.sal, self.procond, self.proconhsmcfg, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if self.confirmation == CONFIRMATION_CONFIRMED && !is_password_nonzero(&self.pw) {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid and remains unlocked with no active lockout.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify()
            && self.confirmation == CONFIRMATION_UNLOCKED
            && self.procond == 0
            && self.proconhsmcfg == 0
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        write_u32_le(&mut out, 0x000, self.procond);
        write_u32_le(&mut out, 0x004, self.proconhsmcfg);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x120, self.sal);
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

// ---------------------------------------------------------------------------
// UCB_DBG (TC3xx & TC4xx)
// ---------------------------------------------------------------------------

const fn dbg_crc(sal: u32, procondbg: u32, pw: &[u32; 8]) -> u32 {
    let words = [
        sal, procondbg, pw[0], pw[1], pw[2], pw[3], pw[4], pw[5], pw[6], pw[7],
    ];
    crc32_u32_words(&words)
}

/// AURIX TC3xx 512-byte `UCB_DBG_ORIG` / `UCB_DBG_COPY` image.
///
/// Defaults to debug unlocked (`PROCONDBG.OCDSDIS = 0`) and
/// `CONFIRMATION_UNLOCKED`. Locking debug requires explicit opt-in via
/// [`Self::with_debug_lock_and_password`] and [`Self::confirm_production`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc3xxUcbDbg {
    /// Debug interface protection control (`PROCONDBG`, `0x000`).
    pub procondbg: u32,
    /// Reserved padding (`0x004..0x100`).
    pub reserved0: [u8; 252],
    /// 256-bit debug unlock password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// Reserved padding (`0x120..0x1E8`).
    pub reserved1: [u8; 200],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc3xxUcbDbg {
    /// Construct an unlocked development `UCB_DBG` with OCD enabled.
    #[must_use]
    pub const fn new_unlocked() -> Self {
        let pw = [0u32; 8];
        let crc = dbg_crc(0, 0, &pw);
        Self {
            procondbg: 0,
            reserved0: [0u8; 252],
            pw,
            reserved1: [0u8; 200],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Return `true` if the On-Chip Debug interface is locked (`OCDSDIS == 1`).
    #[must_use]
    pub const fn is_debug_locked(&self) -> bool {
        (self.procondbg & PROCONDBG_OCDSDIS_BIT) != 0
    }

    /// Explicitly lock the debug interface with a non-zero 256-bit unlock password.
    ///
    /// # Panics
    /// Panics at compile time or runtime if `pw` is all zeroes.
    #[must_use]
    pub const fn with_debug_lock_and_password(mut self, pw: [u32; 8]) -> Self {
        assert!(
            is_password_nonzero(&pw),
            "Refusing to lock UCB_DBG with an all-zero password"
        );
        self.procondbg |= PROCONDBG_OCDSDIS_BIT;
        self.pw = pw;
        let crc = dbg_crc(0, self.procondbg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm UCB_DBG with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and password guard.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = dbg_crc(0, self.procondbg, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if (self.is_debug_locked() || self.confirmation == CONFIRMATION_CONFIRMED)
            && !is_password_nonzero(&self.pw)
        {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid, unlocked, and leaves debug access enabled.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify() && self.confirmation == CONFIRMATION_UNLOCKED && !self.is_debug_locked()
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        write_u32_le(&mut out, 0x000, self.procondbg);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

/// AURIX TC4xx (TC1.8) 512-byte DMU `UCB_DBG_ORIG` / `UCB_DBG_COPY` image.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tc4xxUcbDbg {
    /// Debug interface protection control (`PROCONDBG`, `0x000`).
    pub procondbg: u32,
    /// Reserved padding (`0x004..0x100`).
    pub reserved0: [u8; 252],
    /// 256-bit debug unlock password (`0x100..0x120`).
    pub pw: [u32; 8],
    /// System Address of this UCB block in TC4xx DMU UCB space (`0x120`).
    pub sal: u32,
    /// Reserved padding (`0x124..0x1E8`).
    pub reserved1: [u8; 196],
    /// IEEE 802.3 CRC-32 (`0x1E8`).
    pub crc: u32,
    /// Bitwise inverted CRC-32 (`0x1EC`).
    pub crc_n: u32,
    /// UCB confirmation word (`0x1F0`).
    pub confirmation: u32,
    /// Reserved trailing padding (`0x1F4..0x200`).
    pub reserved2: [u8; 12],
}

impl Tc4xxUcbDbg {
    /// Construct an unlocked TC4xx `UCB_DBG_ORIG` (`0xAE40_7800`).
    #[must_use]
    pub const fn new_orig() -> Self {
        Self::new_at(TC4XX_UCB_DBG_ORIG)
    }

    /// Construct an unlocked TC4xx `UCB_DBG_COPY` (`0xAE40_8000`).
    #[must_use]
    pub const fn new_copy() -> Self {
        Self::new_at(TC4XX_UCB_DBG_COPY)
    }

    /// Construct an unlocked TC4xx `UCB_DBG` at an explicit `sal` address.
    #[must_use]
    pub const fn new_at(sal: u32) -> Self {
        let pw = [0u32; 8];
        let crc = dbg_crc(sal, 0, &pw);
        Self {
            procondbg: 0,
            reserved0: [0u8; 252],
            pw,
            sal,
            reserved1: [0u8; 196],
            crc,
            crc_n: !crc,
            confirmation: CONFIRMATION_UNLOCKED,
            reserved2: [0u8; 12],
        }
    }

    /// Return `true` if the On-Chip Debug interface is locked (`OCDSDIS == 1`).
    #[must_use]
    pub const fn is_debug_locked(&self) -> bool {
        (self.procondbg & PROCONDBG_OCDSDIS_BIT) != 0
    }

    /// Explicitly lock the debug interface with a non-zero 256-bit unlock password.
    ///
    /// # Panics
    /// Panics if `pw` is all zeroes.
    #[must_use]
    pub const fn with_debug_lock_and_password(mut self, pw: [u32; 8]) -> Self {
        assert!(
            is_password_nonzero(&pw),
            "Refusing to lock TC4xx UCB_DBG with an all-zero password"
        );
        self.procondbg |= PROCONDBG_OCDSDIS_BIT;
        self.pw = pw;
        let crc = dbg_crc(self.sal, self.procondbg, &self.pw);
        self.crc = crc;
        self.crc_n = !crc;
        self
    }

    /// Explicitly opt in to production confirmation (`CONFIRMATION_CONFIRMED`).
    ///
    /// # Panics
    /// Panics if `self.pw` is all zeroes.
    #[must_use]
    pub const fn confirm_production(mut self) -> Self {
        assert!(
            is_password_nonzero(&self.pw),
            "Refusing to confirm TC4xx UCB_DBG with an all-zero password"
        );
        self.confirmation = CONFIRMATION_CONFIRMED;
        self
    }

    /// Verify CRC-32, inverted CRC-32, confirmation code, and password guard.
    #[must_use]
    pub const fn verify(&self) -> bool {
        let expected_crc = dbg_crc(self.sal, self.procondbg, &self.pw);
        if self.crc != expected_crc || self.crc_n != !expected_crc {
            return false;
        }
        if UcbConfirmation::from_u32(self.confirmation).is_none() {
            return false;
        }
        if (self.is_debug_locked() || self.confirmation == CONFIRMATION_CONFIRMED)
            && !is_password_nonzero(&self.pw)
        {
            return false;
        }
        true
    }

    /// Verify that this UCB is valid, unlocked, and leaves debug access enabled.
    #[must_use]
    pub const fn verify_dev_safe(&self) -> bool {
        self.verify() && self.confirmation == CONFIRMATION_UNLOCKED && !self.is_debug_locked()
    }

    /// Serialize into an exact 512-byte little-endian UCB image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; UCB_SIZE] {
        let mut out = [0u8; UCB_SIZE];
        write_u32_le(&mut out, 0x000, self.procondbg);
        let mut p = 0;
        while p < 8 {
            write_u32_le(&mut out, 0x100 + p * 4, self.pw[p]);
            p += 1;
        }
        write_u32_le(&mut out, 0x120, self.sal);
        write_u32_le(&mut out, 0x1E8, self.crc);
        write_u32_le(&mut out, 0x1EC, self.crc_n);
        write_u32_le(&mut out, 0x1F0, self.confirmation);
        out
    }
}

/// Convenience helper: compute IEEE 802.3 CRC-32 over an arbitrary byte slice
/// and return `(crc, !crc)`.
#[must_use]
pub const fn crc32_with_inverse(data: &[u8]) -> (u32, u32) {
    let crc = ieee802_3_crc32(data);
    (crc, !crc)
}

const _: () = assert!(core::mem::size_of::<SwapMarkerEntry>() == 16);
const _: () = assert!(core::mem::size_of::<Tc3xxUcbSwap>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc4xxUcbSwap>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc3xxUcbPflash>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc4xxUcbPflash>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc3xxUcbDflash>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc4xxUcbDflash>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc3xxUcbDbg>() == UCB_SIZE);
const _: () = assert!(core::mem::size_of::<Tc4xxUcbDbg>() == UCB_SIZE);
