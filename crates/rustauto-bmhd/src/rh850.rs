//! Zero-dependency `#![no_std]` compile-time Option Byte (`OPBT`) generator
//! for Renesas RH850/U2x (G4MH / U2A / U2B) Configuration Setting Area (CSA).
//!
//! RH850/U2x microcontrollers read 8 Option Byte 32-bit words (`OPBT0`..`OPBT7`,
//! 32 bytes) from the Configuration Setting Area (`0xFF32_0080`) on reset to
//! configure clock startup, watchdog auto-start, lockstep mode, Dual-Map A/B
//! bank selection, on-chip debug (OCD) access, and 128-bit security IDs.
//!
//! All typed builders default to safe development states (erased Flash polarity
//! `1`: OCD enabled, watchdog auto-start disabled, internal oscillator startup,
//! Single-Map mode, erased security ID). Locking OCD requires an explicit
//! opt-in API ([`Rh850OptionBytesBuilder::with_ocd_locked_production`]) with a
//! non-trivial 128-bit security ID.
//!
//! # Example
//!
//! ```no_run
//! use rustauto_bmhd::rh850::{
//!     ClockStartup, DualMapMode, LockstepMode, Rh850Bank, Rh850OptionBytes,
//!     Rh850OptionBytesBuilder, WatchdogAutoStart,
//! };
//!
//! #[unsafe(link_section = ".opbt")]
//! #[used]
//! static RH850_OPBT: Rh850OptionBytes = Rh850OptionBytesBuilder::new()
//!     .clock_startup(ClockStartup::MainOsc20MHz)
//!     .watchdog(WatchdogAutoStart::Disabled)
//!     .lockstep(LockstepMode::AllEnabled)
//!     .dual_map(DualMapMode::DualMap { active_bank: Rh850Bank::BankA })
//!     .build();
//! ```

/// Base address of RH850/U2x Option Bytes (`OPBT0`..`OPBT7`) in Configuration Setting Area.
pub const RH850_OPBT_ORIGIN: u32 = 0xFF32_0080;

/// Number of 32-bit Option Byte words (`OPBT0`..`OPBT7`).
pub const RH850_OPBT_WORD_COUNT: usize = 8;

/// Total size in bytes of the RH850/U2x Option Byte block (`32` bytes / `0x20`).
pub const RH850_OPBT_SIZE: usize = RH850_OPBT_WORD_COUNT * 4;

/// Linker section name expected by `bsp/rh850-u2x/memory.x`.
pub const RH850_OPBT_SECTION: &str = ".opbt";

/// Active-high On-Chip Debug (OCD) enable bit in `OPBT0` (bit 31: `1` = OCD enabled,
/// `0` = OCD disabled / debug locked).
pub const OPBT0_OCD_ENABLE_BIT: u32 = 1 << 31;

/// Watchdog auto-start disable bit in `OPBT0` (bit 28: `1` = disabled on reset,
/// `0` = auto-start enabled).
pub const OPBT0_WDTA0_DISABLE_BIT: u32 = 1 << 28;

/// Watchdog overflow period field mask in `OPBT0` (bits `[27:25]`).
pub const OPBT0_WDTA0_OVF_MASK: u32 = 0x7 << 25;

/// Clock startup source field mask in `OPBT0` (bits `[2:0]`).
pub const OPBT0_CLK_SRC_MASK: u32 = 0x7;

/// PLL startup divider/multiplier field mask in `OPBT1` (bits `[7:0]`).
pub const OPBT1_PLL_DIV_MASK: u32 = 0xFF;

/// PE0..PE3 lockstep enable bitmask in `OPBT2` (bits `[3:0]`: `1` = lockstep enabled,
/// `0` = independent / checker disabled).
pub const OPBT2_LOCKSTEP_MASK: u32 = 0xF;

/// Dual-Map enable bit in `OPBT3` (bit 0: `1` = Single Map, `0` = Dual Map A/B).
pub const OPBT3_SINGLE_MAP_BIT: u32 = 1 << 0;

/// Dual-Map active bank selection bit in `OPBT3` (bit 1: `1` = Bank A active,
/// `0` = Bank B active).
pub const OPBT3_BANK_A_ACTIVE_BIT: u32 = 1 << 1;

/// Safe development default for `OPBT0` (erased Flash polarity `1`: watchdog disabled on
/// reset, internal oscillator startup, PE0 reset vector `0x0000_0000`, OCD enabled).
pub const OPBT0_DEFAULT: u32 = 0xFFFF_FFFF;

/// Default erased/safe values for `OPBT0`..`OPBT7`.
pub const OPBT_DEFAULT_WORDS: [u32; RH850_OPBT_WORD_COUNT] = [OPBT0_DEFAULT; RH850_OPBT_WORD_COUNT];

/// Clock startup source encoded in `OPBT0[2:0]`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockStartup {
    /// Internal High-Speed Oscillator (`0b111`, erased Flash default).
    InternalOscillator = 0b111,
    /// External 16 MHz MainOSC crystal (`0b001`).
    MainOsc16MHz = 0b001,
    /// External 20 MHz MainOSC crystal (`0b010`).
    MainOsc20MHz = 0b010,
    /// External 24 MHz MainOSC crystal (`0b011`).
    MainOsc24MHz = 0b011,
    /// External 40 MHz MainOSC crystal (`0b100`).
    MainOsc40MHz = 0b100,
}

impl ClockStartup {
    /// Decode `OPBT0[2:0]` into a [`ClockStartup`] variant.
    #[must_use]
    pub const fn from_opbt0(opbt0: u32) -> Option<Self> {
        match opbt0 & OPBT0_CLK_SRC_MASK {
            0b111 => Some(Self::InternalOscillator),
            0b001 => Some(Self::MainOsc16MHz),
            0b010 => Some(Self::MainOsc20MHz),
            0b011 => Some(Self::MainOsc24MHz),
            0b100 => Some(Self::MainOsc40MHz),
            _ => None,
        }
    }
}

/// Watchdog (`WDTA0`) reset auto-start configuration encoded in `OPBT0[28:25]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchdogAutoStart {
    /// Watchdog auto-start disabled after reset (default erased Flash state).
    Disabled,
    /// Watchdog auto-start enabled after reset with 3-bit overflow selector (`0..=7`).
    Enabled {
        /// Overflow period selector (`0..=7` encoded in `OPBT0[27:25]`).
        overflow_sel: u8,
    },
}

/// Processor Element lockstep checker mode encoded in `OPBT2[3:0]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockstepMode {
    /// All checker cores enabled (`0b1111`, default safety state).
    AllEnabled,
    /// All checker cores disabled (`0b0000`, split-lock / performance mode).
    AllDisabled,
    /// Explicit 4-bit per-PE lockstep bitmask (bit `n` = PE`n` lockstep enabled).
    PerPeMask(u8),
}

impl LockstepMode {
    /// Return the 4-bit `OPBT2[3:0]` encoding.
    #[must_use]
    pub const fn mask(self) -> u32 {
        match self {
            Self::AllEnabled => 0xF,
            Self::AllDisabled => 0x0,
            Self::PerPeMask(m) => (m as u32) & OPBT2_LOCKSTEP_MASK,
        }
    }
}

/// Active Code Flash bank in RH850/U2x Dual-Map mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rh850Bank {
    /// Bank A mapped to `0x0000_0000` (default active bank).
    BankA,
    /// Bank B mapped to `0x0000_0000` (alternate OTA bank).
    BankB,
}

impl Rh850Bank {
    /// Return the opposite bank (`BankA <-> BankB`).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::BankA => Self::BankB,
            Self::BankB => Self::BankA,
        }
    }
}

/// Code Flash address mapping mode encoded in `OPBT3[1:0]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualMapMode {
    /// Single-Map contiguous Code Flash (`OPBT3[0] = 1`, default).
    SingleMap,
    /// Dual-Map A/B Code Flash with the selected `active_bank` (`OPBT3[0] = 0`).
    DualMap {
        /// Active bank executed at reset (`0x0000_0000`).
        active_bank: Rh850Bank,
    },
}

/// 128-bit RH850/U2x OCD / Flash Security ID stored across `OPBT4`..`OPBT7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityId {
    /// Four 32-bit security ID words (`OPBT4`..`OPBT7`).
    pub words: [u32; 4],
}

impl SecurityId {
    /// Default erased security ID (`[0xFFFF_FFFF; 4]`, unlocked development state).
    pub const ERASED: Self = Self {
        words: [0xFFFF_FFFF; 4],
    };

    /// Construct a security ID from four 32-bit words.
    #[must_use]
    pub const fn new(words: [u32; 4]) -> Self {
        Self { words }
    }

    /// Return `true` if the security ID is neither all-zero nor all-`0xFFFF_FFFF`.
    #[must_use]
    pub const fn is_nontrivial(&self) -> bool {
        let mut all_zero = true;
        let mut all_ff = true;
        let mut i = 0;
        while i < 4 {
            if self.words[i] != 0 {
                all_zero = false;
            }
            if self.words[i] != 0xFFFF_FFFF {
                all_ff = false;
            }
            i += 1;
        }
        !all_zero && !all_ff
    }
}

/// Fluent `const fn` builder for typed RH850/U2x [`Rh850OptionBytes`] (`OPBT0`..`OPBT7`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rh850OptionBytesBuilder {
    words: [u32; RH850_OPBT_WORD_COUNT],
}

impl Rh850OptionBytesBuilder {
    /// Create a new builder initialized to safe erased-Flash development defaults
    /// (OCD enabled, watchdog disabled, internal oscillator, Single-Map, all lockstep enabled).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            words: OPBT_DEFAULT_WORDS,
        }
    }

    /// Configure the clock startup source in `OPBT0[2:0]`.
    #[must_use]
    pub const fn clock_startup(mut self, src: ClockStartup) -> Self {
        self.words[0] = (self.words[0] & !OPBT0_CLK_SRC_MASK) | (src as u32);
        self
    }

    /// Configure the PLL startup divider/multiplier byte in `OPBT1[7:0]`.
    #[must_use]
    pub const fn pll_startup_div(mut self, div: u8) -> Self {
        self.words[1] = (self.words[1] & !OPBT1_PLL_DIV_MASK) | (div as u32);
        self
    }

    /// Configure `WDTA0` reset auto-start behavior in `OPBT0[28:25]`.
    ///
    /// # Panics
    /// Panics if `WatchdogAutoStart::Enabled { overflow_sel }` has `overflow_sel > 7`.
    #[must_use]
    pub const fn watchdog(mut self, mode: WatchdogAutoStart) -> Self {
        match mode {
            WatchdogAutoStart::Disabled => {
                self.words[0] |= OPBT0_WDTA0_DISABLE_BIT | OPBT0_WDTA0_OVF_MASK;
            }
            WatchdogAutoStart::Enabled { overflow_sel } => {
                assert!(overflow_sel <= 7, "WDTA0 overflow_sel must be in 0..=7");
                self.words[0] &= !(OPBT0_WDTA0_DISABLE_BIT | OPBT0_WDTA0_OVF_MASK);
                self.words[0] |= ((overflow_sel as u32) & 0x7) << 25;
            }
        }
        self
    }

    /// Configure PE0..PE3 lockstep mode in `OPBT2[3:0]`.
    #[must_use]
    pub const fn lockstep(mut self, mode: LockstepMode) -> Self {
        self.words[2] = (self.words[2] & !OPBT2_LOCKSTEP_MASK) | mode.mask();
        self
    }

    /// Configure Single-Map vs Dual-Map A/B bank selection in `OPBT3[1:0]`.
    #[must_use]
    pub const fn dual_map(mut self, mode: DualMapMode) -> Self {
        match mode {
            DualMapMode::SingleMap => {
                self.words[3] |= OPBT3_SINGLE_MAP_BIT | OPBT3_BANK_A_ACTIVE_BIT;
            }
            DualMapMode::DualMap { active_bank } => {
                self.words[3] &= !OPBT3_SINGLE_MAP_BIT;
                match active_bank {
                    Rh850Bank::BankA => self.words[3] |= OPBT3_BANK_A_ACTIVE_BIT,
                    Rh850Bank::BankB => self.words[3] &= !OPBT3_BANK_A_ACTIVE_BIT,
                }
            }
        }
        self
    }

    /// Set the 128-bit Security ID in `OPBT4`..`OPBT7` while leaving OCD enabled.
    #[must_use]
    pub const fn security_id(mut self, id: SecurityId) -> Self {
        self.words[4] = id.words[0];
        self.words[5] = id.words[1];
        self.words[6] = id.words[2];
        self.words[7] = id.words[3];
        self
    }

    /// Explicitly opt in to production On-Chip Debug lock (`OPBT0[31] = 0`)
    /// paired with a non-trivial 128-bit Security ID in `OPBT4`..`OPBT7`.
    ///
    /// # Panics
    /// Panics at compile time or runtime if `security_id` is all zeroes or all `0xFFFF_FFFF`.
    #[must_use]
    pub const fn with_ocd_locked_production(mut self, security_id: SecurityId) -> Self {
        assert!(
            security_id.is_nontrivial(),
            "Refusing to lock RH850 OCD with a trivial (all-0 or all-FF) Security ID"
        );
        self.words[0] &= !OPBT0_OCD_ENABLE_BIT;
        self.words[4] = security_id.words[0];
        self.words[5] = security_id.words[1];
        self.words[6] = security_id.words[2];
        self.words[7] = security_id.words[3];
        self
    }

    /// Finalize into an [`Rh850OptionBytes`] block.
    #[must_use]
    pub const fn build(self) -> Rh850OptionBytes {
        Rh850OptionBytes { words: self.words }
    }
}

impl Default for Rh850OptionBytesBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Renesas RH850/U2x 32-byte Option Byte (`OPBT0`..`OPBT7`) configuration block.
///
/// Mapped to `OPBT_AREA` (`0xFF32_0080`, length `32`) via `#[unsafe(link_section = ".opbt")]`
/// in `bsp/rh850-u2x/memory.x` and `bsp/rh850-u2x/memory-dualmap.x`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rh850OptionBytes {
    /// Option Byte words `OPBT0`..`OPBT7` in little-endian layout.
    pub words: [u32; RH850_OPBT_WORD_COUNT],
}

impl Rh850OptionBytes {
    /// Construct a safe development RH850/U2x Option Byte image with OCD enabled
    /// and standard Code Flash boot defaults.
    #[must_use]
    pub const fn default_u2x() -> Self {
        Self {
            words: OPBT_DEFAULT_WORDS,
        }
    }

    /// Start a typed [`Rh850OptionBytesBuilder`] initialized to safe development defaults.
    #[must_use]
    pub const fn builder() -> Rh850OptionBytesBuilder {
        Rh850OptionBytesBuilder::new()
    }

    /// Construct an Option Byte image from explicit `OPBT0`..`OPBT7` words.
    #[must_use]
    pub const fn from_words(words: [u32; RH850_OPBT_WORD_COUNT]) -> Self {
        Self { words }
    }

    /// Construct an Option Byte image with a custom `OPBT0` word and safe defaults
    /// for `OPBT1`..`OPBT7`.
    #[must_use]
    pub const fn with_opbt0(opbt0: u32) -> Self {
        let mut words = OPBT_DEFAULT_WORDS;
        words[0] = opbt0;
        Self { words }
    }

    /// Return `OPBT0` (primary boot, clock, watchdog, and OCD control word).
    #[must_use]
    pub const fn opbt0(&self) -> u32 {
        self.words[0]
    }

    /// Return `true` if On-Chip Debug (OCD) access remains enabled (`OPBT0` bit 31 = 1).
    #[must_use]
    pub const fn is_ocd_enabled(&self) -> bool {
        (self.words[0] & OPBT0_OCD_ENABLE_BIT) != 0
    }

    /// Return `true` if watchdog auto-start is enabled (`OPBT0` bit 28 = 0).
    #[must_use]
    pub const fn is_watchdog_auto_start(&self) -> bool {
        (self.words[0] & OPBT0_WDTA0_DISABLE_BIT) == 0
    }

    /// Decode the clock startup source from `OPBT0[2:0]`.
    #[must_use]
    pub const fn clock_startup(&self) -> Option<ClockStartup> {
        ClockStartup::from_opbt0(self.words[0])
    }

    /// Return the 4-bit PE0..PE3 lockstep enable mask from `OPBT2[3:0]`.
    #[must_use]
    pub const fn lockstep_mask(&self) -> u8 {
        (self.words[2] & OPBT2_LOCKSTEP_MASK) as u8
    }

    /// Decode the Single-Map / Dual-Map A/B bank selection from `OPBT3[1:0]`.
    #[must_use]
    pub const fn dual_map_mode(&self) -> DualMapMode {
        if (self.words[3] & OPBT3_SINGLE_MAP_BIT) != 0 {
            DualMapMode::SingleMap
        } else if (self.words[3] & OPBT3_BANK_A_ACTIVE_BIT) != 0 {
            DualMapMode::DualMap {
                active_bank: Rh850Bank::BankA,
            }
        } else {
            DualMapMode::DualMap {
                active_bank: Rh850Bank::BankB,
            }
        }
    }

    /// Return the 128-bit Security ID from `OPBT4`..`OPBT7`.
    #[must_use]
    pub const fn security_id(&self) -> SecurityId {
        SecurityId {
            words: [self.words[4], self.words[5], self.words[6], self.words[7]],
        }
    }

    /// Return a copy of this Option Byte block with Dual-Map active bank switched
    /// to `target_bank` (preserving all other bits).
    #[must_use]
    pub const fn with_dual_map_bank(mut self, target_bank: Rh850Bank) -> Self {
        self.words[3] &= !OPBT3_SINGLE_MAP_BIT;
        match target_bank {
            Rh850Bank::BankA => self.words[3] |= OPBT3_BANK_A_ACTIVE_BIT,
            Rh850Bank::BankB => self.words[3] &= !OPBT3_BANK_A_ACTIVE_BIT,
        }
        self
    }

    /// Verify that this Option Byte block is safe for development Flash programming:
    /// - `OPBT0` is non-zero (rejects uninitialized zero-filled sections)
    /// - On-Chip Debug (`OPBT0_OCD_ENABLE_BIT`) is enabled so the board is not locked out
    /// - Not all `OPBT0`..`OPBT7` words are zero
    #[must_use]
    pub const fn verify(&self) -> bool {
        if self.words[0] == 0 {
            return false;
        }
        if !self.is_ocd_enabled() {
            return false;
        }
        let mut any_nonzero = false;
        let mut i = 0;
        while i < RH850_OPBT_WORD_COUNT {
            if self.words[i] != 0 {
                any_nonzero = true;
            }
            i += 1;
        }
        any_nonzero
    }

    /// Verify a production Option Byte block (permits OCD lock only if a
    /// non-trivial 128-bit Security ID is present in `OPBT4`..`OPBT7`).
    #[must_use]
    pub const fn verify_production(&self) -> bool {
        if self.words[0] == 0 {
            return false;
        }
        if !self.is_ocd_enabled() && !self.security_id().is_nontrivial() {
            return false;
        }
        true
    }

    /// Serialize this Option Byte block into its exact 32-byte little-endian image.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; RH850_OPBT_SIZE] {
        let mut out = [0u8; RH850_OPBT_SIZE];
        let mut i = 0;
        while i < RH850_OPBT_WORD_COUNT {
            let le = self.words[i].to_le_bytes();
            let base = i * 4;
            out[base] = le[0];
            out[base + 1] = le[1];
            out[base + 2] = le[2];
            out[base + 3] = le[3];
            i += 1;
        }
        out
    }

    /// Deserialize a 32-byte little-endian slice/array into [`Rh850OptionBytes`].
    #[must_use]
    pub const fn from_bytes(bytes: &[u8; RH850_OPBT_SIZE]) -> Self {
        let mut words = [0u32; RH850_OPBT_WORD_COUNT];
        let mut i = 0;
        while i < RH850_OPBT_WORD_COUNT {
            let base = i * 4;
            words[i] = u32::from_le_bytes([
                bytes[base],
                bytes[base + 1],
                bytes[base + 2],
                bytes[base + 3],
            ]);
            i += 1;
        }
        Self { words }
    }
}

const _: () = assert!(core::mem::size_of::<Rh850OptionBytes>() == RH850_OPBT_SIZE);

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;

    #[test]
    fn default_u2x_option_bytes_layout_and_roundtrip() {
        assert_eq!(size_of::<Rh850OptionBytes>(), 32);
        const OPBT: Rh850OptionBytes = Rh850OptionBytes::default_u2x();
        assert!(OPBT.verify());
        assert!(OPBT.verify_production());
        assert!(OPBT.is_ocd_enabled());
        assert!(!OPBT.is_watchdog_auto_start());
        assert_eq!(OPBT.clock_startup(), Some(ClockStartup::InternalOscillator));
        assert_eq!(OPBT.lockstep_mask(), 0xF);
        assert_eq!(OPBT.dual_map_mode(), DualMapMode::SingleMap);
        assert_eq!(OPBT.security_id(), SecurityId::ERASED);
        assert_eq!(OPBT.opbt0(), OPBT0_DEFAULT);

        let raw = OPBT.to_bytes();
        assert_eq!(raw, [0xFFu8; 32]);
        assert_eq!(Rh850OptionBytes::from_bytes(&raw), OPBT);
    }

    #[test]
    fn verify_rejects_zero_and_ocd_locked_option_bytes() {
        let zeroed = Rh850OptionBytes::from_words([0u32; RH850_OPBT_WORD_COUNT]);
        assert!(!zeroed.verify());
        assert!(!zeroed.verify_production());
        assert!(!zeroed.is_ocd_enabled());

        let ocd_locked = Rh850OptionBytes::with_opbt0(OPBT0_DEFAULT & !OPBT0_OCD_ENABLE_BIT);
        assert!(!ocd_locked.is_ocd_enabled());
        assert!(!ocd_locked.verify());
        // Trivial erased security ID with OCD locked must fail production verify too.
        assert!(!ocd_locked.verify_production());

        let custom_ok = Rh850OptionBytes::with_opbt0(0xFFFF_FFFE);
        assert!(custom_ok.is_ocd_enabled());
        assert!(custom_ok.verify());
        let roundtrip = Rh850OptionBytes::from_bytes(&custom_ok.to_bytes());
        assert_eq!(roundtrip, custom_ok);
    }

    #[test]
    fn typed_builder_encodes_clock_wdt_lockstep_dualmap_and_security_id() {
        const SEC_ID: SecurityId =
            SecurityId::new([0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF01]);
        const OPBT: Rh850OptionBytes = Rh850OptionBytes::builder()
            .clock_startup(ClockStartup::MainOsc20MHz)
            .pll_startup_div(0x28)
            .watchdog(WatchdogAutoStart::Enabled { overflow_sel: 5 })
            .lockstep(LockstepMode::PerPeMask(0b0011))
            .dual_map(DualMapMode::DualMap {
                active_bank: Rh850Bank::BankB,
            })
            .security_id(SEC_ID)
            .build();

        assert!(OPBT.verify());
        assert!(OPBT.is_ocd_enabled());
        assert_eq!(OPBT.clock_startup(), Some(ClockStartup::MainOsc20MHz));
        assert_eq!(OPBT.words[1] & OPBT1_PLL_DIV_MASK, 0x28);
        assert!(OPBT.is_watchdog_auto_start());
        assert_eq!((OPBT.words[0] & OPBT0_WDTA0_OVF_MASK) >> 25, 5);
        assert_eq!(OPBT.lockstep_mask(), 0b0011);
        assert_eq!(
            OPBT.dual_map_mode(),
            DualMapMode::DualMap {
                active_bank: Rh850Bank::BankB,
            }
        );
        assert_eq!(OPBT.security_id(), SEC_ID);

        let swapped = OPBT.with_dual_map_bank(Rh850Bank::BankA);
        assert_eq!(
            swapped.dual_map_mode(),
            DualMapMode::DualMap {
                active_bank: Rh850Bank::BankA,
            }
        );
        assert_eq!(swapped.words[0], OPBT.words[0]);

        let prod_locked = Rh850OptionBytes::builder()
            .clock_startup(ClockStartup::MainOsc24MHz)
            .with_ocd_locked_production(SEC_ID)
            .build();
        assert!(!prod_locked.is_ocd_enabled());
        assert!(!prod_locked.verify());
        assert!(prod_locked.verify_production());
        assert_eq!(prod_locked.security_id(), SEC_ID);
    }

    #[test]
    #[should_panic(expected = "trivial")]
    fn ocd_lock_rejects_erased_security_id() {
        let _ = Rh850OptionBytes::builder().with_ocd_locked_production(SecurityId::ERASED);
    }

    #[test]
    #[should_panic(expected = "trivial")]
    fn ocd_lock_rejects_zero_security_id() {
        let _ = Rh850OptionBytes::builder().with_ocd_locked_production(SecurityId::new([0; 4]));
    }
}
