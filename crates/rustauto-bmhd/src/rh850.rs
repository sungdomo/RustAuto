//! Zero-dependency `#![no_std]` compile-time Option Byte (`OPBT`) generator
//! for Renesas RH850/U2x (G4MH / U2A / U2B) Configuration Setting Area (CSA).
//!
//! RH850/U2x microcontrollers read 8 Option Byte 32-bit words (`OPBT0`..`OPBT7`,
//! 32 bytes) from the Configuration Setting Area (`0xFF32_0080`) on reset to
//! configure reset vector behavior, clock/PLL defaults, watchdog state, and
//! on-chip debug (OCD) access.
//!
//! # Example
//!
//! ```no_run
//! use rustauto_bmhd::rh850::Rh850OptionBytes;
//!
//! #[unsafe(link_section = ".opbt")]
//! #[used]
//! static RH850_OPBT: Rh850OptionBytes = Rh850OptionBytes::default_u2x();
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

/// Safe development default for `OPBT0` (erased Flash polarity `1`: watchdog disabled on
/// reset, internal oscillator startup, PE0 reset vector `0x0000_0000`, OCD enabled).
pub const OPBT0_DEFAULT: u32 = 0xFFFF_FFFF;

/// Default erased/safe values for `OPBT0`..`OPBT7`.
pub const OPBT_DEFAULT_WORDS: [u32; RH850_OPBT_WORD_COUNT] = [OPBT0_DEFAULT; RH850_OPBT_WORD_COUNT];

/// Renesas RH850/U2x 32-byte Option Byte (`OPBT0`..`OPBT7`) configuration block.
///
/// Mapped to `OPBT_AREA` (`0xFF32_0080`, length `32`) via `#[unsafe(link_section = ".opbt")]`
/// in `bsp/rh850-u2x/memory.x`.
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

    /// Verify that this Option Byte block is safe for Flash programming:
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
        assert!(OPBT.is_ocd_enabled());
        assert_eq!(OPBT.opbt0(), OPBT0_DEFAULT);

        let raw = OPBT.to_bytes();
        assert_eq!(raw, [0xFFu8; 32]);
        assert_eq!(Rh850OptionBytes::from_bytes(&raw), OPBT);
    }

    #[test]
    fn verify_rejects_zero_and_ocd_locked_option_bytes() {
        let zeroed = Rh850OptionBytes::from_words([0u32; RH850_OPBT_WORD_COUNT]);
        assert!(!zeroed.verify());
        assert!(!zeroed.is_ocd_enabled());

        let ocd_locked = Rh850OptionBytes::with_opbt0(OPBT0_DEFAULT & !OPBT0_OCD_ENABLE_BIT);
        assert!(!ocd_locked.is_ocd_enabled());
        assert!(!ocd_locked.verify());

        let custom_ok = Rh850OptionBytes::with_opbt0(0xFFFF_FFFE);
        assert!(custom_ok.is_ocd_enabled());
        assert!(custom_ok.verify());
        let roundtrip = Rh850OptionBytes::from_bytes(&custom_ok.to_bytes());
        assert_eq!(roundtrip, custom_ok);
    }
}
