//! Port I/O (`GPIO`) and alternate-function pin-muxing HAL for Infineon AURIX
//! TC3xx (`TC1.6.2`) and TC4xx (`TC1.8`).
//!
//! Uses atomic Output Modification Register (`OMR`) writes for glitch-free
//! set/clear/toggle operations without read-modify-write races, supports both
//! TC3xx `IOCR` (`PCx`) and TC4xx `PADCFG` pin muxing, wraps `PDR`/`PADCFG`
//! write protection via [`crate::endinit`], and implements `embedded-hal` 1.0
//! digital I/O traits behind the optional `embedded-hal` Cargo feature.

use core::ptr::{read_volatile, write_volatile};

use crate::{dsync, isync};

/// Maximum pin index within an AURIX 16-pin port (`0..=15`).
pub const MAX_PIN: u8 = 15;

/// AURIX TC3xx Port I/O MMIO base addresses (`P00`..`P41`).
pub mod tc3xx {
    /// Base address of `P00` (`0xF003_A000`).
    pub const PORT00_BASE: usize = 0xF003_A000;
    /// Byte stride between consecutive TC3xx ports (`0x100`).
    pub const PORT_STRIDE: usize = 0x0100;
    /// Maximum TC3xx port index (`41`).
    pub const MAX_PORT: u8 = 41;

    /// Return the MMIO base address of TC3xx port `P<port>` (`0..=41`).
    ///
    /// # Panics
    /// Panics if `port > MAX_PORT` (`41`).
    #[inline(always)]
    pub const fn port_base(port: u8) -> usize {
        assert!(port <= MAX_PORT, "TC3xx port index must be in 0..=41");
        PORT00_BASE + (port as usize) * PORT_STRIDE
    }
}

/// AURIX TC4xx Port I/O MMIO base addresses (`P00`..`P40`).
pub mod tc4xx {
    /// Base address of `P00` (`0xF003_A000`).
    pub const PORT00_BASE: usize = 0xF003_A000;
    /// Byte stride between consecutive TC4xx ports (`0x400`).
    pub const PORT_STRIDE: usize = 0x0400;
    /// Maximum TC4xx port index (`40`).
    pub const MAX_PORT: u8 = 40;

    /// Return the MMIO base address of TC4xx port `P<port>` (`0..=40`).
    ///
    /// # Panics
    /// Panics if `port > MAX_PORT` (`40`).
    #[inline(always)]
    pub const fn port_base(port: u8) -> usize {
        assert!(port <= MAX_PORT, "TC4xx port index must be in 0..=40");
        PORT00_BASE + (port as usize) * PORT_STRIDE
    }
}

/// Port register byte offsets relative to a port base address.
pub mod regs {
    /// Port Output Register (`OUT`, `+0x00`).
    pub const OUT: usize = 0x00;
    /// Port Output Modification Register (`OMR`, `+0x04`).
    pub const OMR: usize = 0x04;
    /// Port Input/Output Control Register 0 (`IOCR0`, pins 0..3, TC3xx, `+0x10`).
    pub const IOCR0: usize = 0x10;
    /// Port Input/Output Control Register 4 (`IOCR4`, pins 4..7, TC3xx, `+0x14`).
    pub const IOCR4: usize = 0x14;
    /// Port Input/Output Control Register 8 (`IOCR8`, pins 8..11, TC3xx, `+0x18`).
    pub const IOCR8: usize = 0x18;
    /// Port Input/Output Control Register 12 (`IOCR12`, pins 12..15, TC3xx, `+0x1C`).
    pub const IOCR12: usize = 0x1C;
    /// Port Input Register (`IN`, `+0x24`).
    pub const IN: usize = 0x24;
    /// Port Pad Driver Mode 0 Register (`PDR0`, pins 0..7, TC3xx, `+0x40`).
    pub const PDR0: usize = 0x40;
    /// Port Pad Driver Mode 1 Register (`PDR1`, pins 8..15, TC3xx, `+0x44`).
    pub const PDR1: usize = 0x44;
    /// TC4xx Pad Configuration Register 0 (`PADCFG0.DRVCFG`, `+0x300`, stride `0x08` per pin).
    pub const TC4XX_PADCFG0_DRVCFG: usize = 0x300;
    /// Byte stride between consecutive TC4xx `PADCFGx` pin blocks (`0x08`).
    pub const TC4XX_PADCFG_STRIDE: usize = 0x08;
}

/// Error returned by GPIO pin configuration helpers.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpioError {
    /// Port base address was null/unaligned or pin index exceeded `15`.
    InvalidPin = 1,
}

impl GpioError {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// 5-bit AURIX `IOCR.PCx` / `PADCFG` pin electrical and alternate-function mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinMode {
    /// High-impedance input with no pull device (`0x00`).
    InputFloating = 0x00,
    /// Input with internal pull-down enabled (`0x01`).
    InputPullDown = 0x01,
    /// Input with internal pull-up enabled (`0x02`).
    InputPullUp = 0x02,
    /// General-purpose push-pull output (`0x10`).
    OutputPushPull = 0x10,
    /// Alternate function 1 push-pull output (`0x11`).
    Alt1PushPull = 0x11,
    /// Alternate function 2 push-pull output (`0x12`).
    Alt2PushPull = 0x12,
    /// Alternate function 3 push-pull output (`0x13`).
    Alt3PushPull = 0x13,
    /// Alternate function 4 push-pull output (`0x14`).
    Alt4PushPull = 0x14,
    /// Alternate function 5 push-pull output (`0x15`).
    Alt5PushPull = 0x15,
    /// Alternate function 6 push-pull output (`0x16`).
    Alt6PushPull = 0x16,
    /// Alternate function 7 push-pull output (`0x17`).
    Alt7PushPull = 0x17,
    /// General-purpose open-drain output (`0x18`).
    OutputOpenDrain = 0x18,
    /// Alternate function 1 open-drain output (`0x19`).
    Alt1OpenDrain = 0x19,
    /// Alternate function 2 open-drain output (`0x1A`).
    Alt2OpenDrain = 0x1A,
    /// Alternate function 3 open-drain output (`0x1B`).
    Alt3OpenDrain = 0x1B,
    /// Alternate function 4 open-drain output (`0x1C`).
    Alt4OpenDrain = 0x1C,
    /// Alternate function 5 open-drain output (`0x1D`).
    Alt5OpenDrain = 0x1D,
    /// Alternate function 6 open-drain output (`0x1E`).
    Alt6OpenDrain = 0x1E,
    /// Alternate function 7 open-drain output (`0x1F`).
    Alt7OpenDrain = 0x1F,
}

impl PinMode {
    /// Return the raw 5-bit `IOCR.PCx` encoding (`0x00..=0x1F`).
    #[inline(always)]
    pub const fn pc_bits(self) -> u8 {
        self as u8
    }

    /// Encode this mode into a TC4xx `PADCFGx.DRVCFG` register value
    /// (`DIR` bit 0, `OD` bit 1, `MODE[6:4]`).
    #[inline(always)]
    pub const fn encode_tc4xx_drvcfg(self) -> u32 {
        let raw = self as u8;
        if raw < 0x10 {
            // Input: DIR = 0, MODE in [6:4]
            ((raw as u32) & 0x7) << 4
        } else {
            // Output: DIR = 1, OD = bit 3, ALT in [6:4]
            let od = if (raw & 0x08) != 0 { 1u32 << 1 } else { 0 };
            let alt = ((raw & 0x07) as u32) << 4;
            1 | od | alt
        }
    }
}

/// Logical digital pin level.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinState {
    /// Logic low (`0`).
    Low = 0,
    /// Logic high (`1`).
    High = 1,
}

/// Encode the `OMR` write word to atomically set `pin` (`0..=15`) high (`PSx = 1`).
#[inline(always)]
pub const fn encode_omr_set(pin: u8) -> u32 {
    1u32 << (pin & 0x0F)
}

/// Encode the `OMR` write word to atomically clear `pin` (`0..=15`) low (`PCLx = 1`).
#[inline(always)]
pub const fn encode_omr_clear(pin: u8) -> u32 {
    1u32 << ((pin & 0x0F) + 16)
}

/// Encode the `OMR` write word to atomically toggle `pin` (`0..=15`) (`PSx = 1, PCLx = 1`).
#[inline(always)]
pub const fn encode_omr_toggle(pin: u8) -> u32 {
    encode_omr_set(pin) | encode_omr_clear(pin)
}

/// Compute the byte offset of the TC3xx `IOCR` register covering `pin` (`0..=15`).
#[inline(always)]
pub const fn tc3xx_iocr_offset(pin: u8) -> usize {
    regs::IOCR0 + (((pin as usize) / 4) * 4)
}

/// Compute the bit shift of `PCx` inside its TC3xx `IOCR` register (`3, 11, 19, 27`).
#[inline(always)]
pub const fn tc3xx_iocr_pc_shift(pin: u8) -> u32 {
    (((pin & 0x03) as u32) * 8) + 3
}

/// Apply `mode` to a TC3xx `IOCR` register word for `pin` (`0..=15`) without altering other pins.
#[inline(always)]
pub const fn encode_tc3xx_iocr_update(current_iocr: u32, pin: u8, mode: PinMode) -> u32 {
    let shift = tc3xx_iocr_pc_shift(pin);
    (current_iocr & !(0x1Fu32 << shift)) | ((mode.pc_bits() as u32) << shift)
}

/// Descriptor identifying a single AURIX port pin (`P<port>.<pin>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortPin {
    port_base: usize,
    pin: u8,
}

impl PortPin {
    /// Construct a [`PortPin`] from an explicit port MMIO base address and pin number (`0..=15`).
    #[inline(always)]
    pub const fn new(port_base: usize, pin: u8) -> Result<Self, GpioError> {
        if port_base == 0 || !port_base.is_multiple_of(4) || pin > MAX_PIN {
            return Err(GpioError::InvalidPin);
        }
        Ok(Self { port_base, pin })
    }

    /// Construct a TC3xx [`PortPin`] for `P<port>.<pin>` (`port` in `0..=41`, `pin` in `0..=15`).
    ///
    /// # Panics
    /// Panics if `port > 41`.
    #[inline(always)]
    pub const fn tc3xx(port: u8, pin: u8) -> Result<Self, GpioError> {
        Self::new(tc3xx::port_base(port), pin)
    }

    /// Construct a TC4xx [`PortPin`] for `P<port>.<pin>` (`port` in `0..=40`, `pin` in `0..=15`).
    ///
    /// # Panics
    /// Panics if `port > 40`.
    #[inline(always)]
    pub const fn tc4xx(port: u8, pin: u8) -> Result<Self, GpioError> {
        Self::new(tc4xx::port_base(port), pin)
    }

    /// Return the MMIO base address of the owning port.
    #[inline(always)]
    pub const fn port_base(&self) -> usize {
        self.port_base
    }

    /// Return the pin index within the port (`0..=15`).
    #[inline(always)]
    pub const fn pin(&self) -> u8 {
        self.pin
    }

    /// Configure this pin's mode on AURIX TC3xx via `IOCR0/4/8/12`.
    ///
    /// # Safety
    /// `self.port_base` must point to a valid TC3xx Port MMIO register block and the
    /// caller must hold exclusive ownership of this pin.
    #[inline]
    pub unsafe fn configure_tc3xx(&self, mode: PinMode) {
        let iocr_ptr = (self.port_base + tc3xx_iocr_offset(self.pin)) as *mut u32;
        unsafe {
            let cur = read_volatile(iocr_ptr);
            write_volatile(iocr_ptr, encode_tc3xx_iocr_update(cur, self.pin, mode));
        }
        dsync();
        isync();
    }

    /// Configure this pin's mode on AURIX TC4xx via `PADCFGx.DRVCFG`.
    ///
    /// # Safety
    /// `self.port_base` must point to a valid TC4xx Port MMIO register block, the
    /// port's `PROT` register must permit configuration writes, and the caller must
    /// hold exclusive ownership of this pin.
    #[inline]
    pub unsafe fn configure_tc4xx(&self, mode: PinMode) {
        let drvcfg_ptr = (self.port_base
            + regs::TC4XX_PADCFG0_DRVCFG
            + (self.pin as usize) * regs::TC4XX_PADCFG_STRIDE) as *mut u32;
        unsafe {
            write_volatile(drvcfg_ptr, mode.encode_tc4xx_drvcfg());
        }
        dsync();
        isync();
    }

    /// Configure this pin as a TC3xx push-pull digital output with initial `initial_state`.
    ///
    /// # Safety
    /// Same requirements as [`configure_tc3xx`](Self::configure_tc3xx).
    #[inline]
    pub unsafe fn into_tc3xx_output(self, initial_state: PinState) -> OutputPin {
        let out = OutputPin { pin: self };
        out.set_state(initial_state);
        unsafe { self.configure_tc3xx(PinMode::OutputPushPull) };
        out
    }

    /// Configure this pin as a TC4xx push-pull digital output with initial `initial_state`.
    ///
    /// # Safety
    /// Same requirements as [`configure_tc4xx`](Self::configure_tc4xx).
    #[inline]
    pub unsafe fn into_tc4xx_output(self, initial_state: PinState) -> OutputPin {
        let out = OutputPin { pin: self };
        out.set_state(initial_state);
        unsafe { self.configure_tc4xx(PinMode::OutputPushPull) };
        out
    }

    /// Configure this pin as a TC3xx digital input with the specified input `mode`.
    ///
    /// # Safety
    /// Same requirements as [`configure_tc3xx`](Self::configure_tc3xx).
    #[inline]
    pub unsafe fn into_tc3xx_input(self, mode: PinMode) -> InputPin {
        unsafe { self.configure_tc3xx(mode) };
        InputPin { pin: self }
    }

    /// Configure this pin as a TC4xx digital input with the specified input `mode`.
    ///
    /// # Safety
    /// Same requirements as [`configure_tc4xx`](Self::configure_tc4xx).
    #[inline]
    pub unsafe fn into_tc4xx_input(self, mode: PinMode) -> InputPin {
        unsafe { self.configure_tc4xx(mode) };
        InputPin { pin: self }
    }
}

/// Configured AURIX digital output pin using atomic `OMR` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputPin {
    pin: PortPin,
}

impl OutputPin {
    /// Wrap an already-configured [`PortPin`] as an [`OutputPin`].
    ///
    /// # Safety
    /// The pin must already be configured as an output in hardware and `pin.port_base`
    /// must be a valid AURIX Port MMIO base address.
    #[inline(always)]
    pub const unsafe fn from_configured(pin: PortPin) -> Self {
        Self { pin }
    }

    /// Return the underlying [`PortPin`] descriptor.
    #[inline(always)]
    pub const fn port_pin(&self) -> PortPin {
        self.pin
    }

    /// Atomically drive the pin high via `OMR.PSx`.
    #[inline(always)]
    pub fn set_high(&self) {
        // SAFETY: `OMR` is a write-only atomic modification register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::OMR) as *mut u32,
                encode_omr_set(self.pin.pin),
            );
        }
        dsync();
    }

    /// Atomically drive the pin low via `OMR.PCLx`.
    #[inline(always)]
    pub fn set_low(&self) {
        // SAFETY: `OMR` is a write-only atomic modification register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::OMR) as *mut u32,
                encode_omr_clear(self.pin.pin),
            );
        }
        dsync();
    }

    /// Atomically set the pin to `state`.
    #[inline(always)]
    pub fn set_state(&self, state: PinState) {
        match state {
            PinState::Low => self.set_low(),
            PinState::High => self.set_high(),
        }
    }

    /// Atomically toggle the pin output level via `OMR.(PSx | PCLx)`.
    #[inline(always)]
    pub fn toggle(&self) {
        // SAFETY: `OMR` is a write-only atomic modification register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::OMR) as *mut u32,
                encode_omr_toggle(self.pin.pin),
            );
        }
        dsync();
    }

    /// Return `true` if the output latch (`OUT`) for this pin is currently high.
    #[inline(always)]
    pub fn is_set_high(&self) -> bool {
        // SAFETY: `OUT` is a readable 32-bit port output register.
        let out = unsafe { read_volatile((self.pin.port_base + regs::OUT) as *const u32) };
        (out & (1u32 << self.pin.pin)) != 0
    }

    /// Return `true` if the output latch (`OUT`) for this pin is currently low.
    #[inline(always)]
    pub fn is_set_low(&self) -> bool {
        !self.is_set_high()
    }
}

/// Configured AURIX digital input pin reading from `IN`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputPin {
    pin: PortPin,
}

impl InputPin {
    /// Wrap an already-configured [`PortPin`] as an [`InputPin`].
    ///
    /// # Safety
    /// The pin must already be configured as an input in hardware and `pin.port_base`
    /// must be a valid AURIX Port MMIO base address.
    #[inline(always)]
    pub const unsafe fn from_configured(pin: PortPin) -> Self {
        Self { pin }
    }

    /// Return the underlying [`PortPin`] descriptor.
    #[inline(always)]
    pub const fn port_pin(&self) -> PortPin {
        self.pin
    }

    /// Return `true` if the sampled input level (`IN`) is high.
    #[inline(always)]
    pub fn is_high(&self) -> bool {
        // SAFETY: `IN` is a read-only 32-bit port input register.
        let val = unsafe { read_volatile((self.pin.port_base + regs::IN) as *const u32) };
        (val & (1u32 << self.pin.pin)) != 0
    }

    /// Return `true` if the sampled input level (`IN`) is low.
    #[inline(always)]
    pub fn is_low(&self) -> bool {
        !self.is_high()
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::ErrorType for OutputPin {
    type Error = core::convert::Infallible;
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::OutputPin for OutputPin {
    #[inline]
    fn set_low(&mut self) -> Result<(), Self::Error> {
        OutputPin::set_low(self);
        Ok(())
    }

    #[inline]
    fn set_high(&mut self) -> Result<(), Self::Error> {
        OutputPin::set_high(self);
        Ok(())
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::StatefulOutputPin for OutputPin {
    #[inline]
    fn is_set_high(&mut self) -> Result<bool, Self::Error> {
        Ok(OutputPin::is_set_high(self))
    }

    #[inline]
    fn is_set_low(&mut self) -> Result<bool, Self::Error> {
        Ok(OutputPin::is_set_low(self))
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::ErrorType for InputPin {
    type Error = core::convert::Infallible;
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::InputPin for InputPin {
    #[inline]
    fn is_high(&mut self) -> Result<bool, Self::Error> {
        Ok(InputPin::is_high(self))
    }

    #[inline]
    fn is_low(&mut self) -> Result<bool, Self::Error> {
        Ok(InputPin::is_low(self))
    }
}
