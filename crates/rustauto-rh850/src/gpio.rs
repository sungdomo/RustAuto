//! Port I/O (`GPIO`) and alternate-function pin-muxing HAL for Renesas RH850/U2x.
//!
//! Provides RAII key-code write protection ([`PortWriteGuard`] over `PKCPROT`
//! and `PWE`), atomic set/clear (`PSR`) and toggle (`PNOT`) helpers, 3-bit
//! alternate-function pin muxing (`PMC`, `PFC`, `PFCE`, `PFCAE`), input buffer
//! and pull-up/pull-down configuration (`PIBC`, `PU`, `PD`), and optional
//! `embedded-hal` 1.0 digital I/O trait implementations behind the
//! `embedded-hal` Cargo feature.

use core::marker::PhantomData;
use core::ptr::{read_volatile, write_volatile};

use crate::{syncm, syncp};

/// Base address of RH850/U2x Port Group 0 (`P0`, `0xFFD9_0000`).
pub const PORT0_BASE: usize = 0xFFD9_0000;
/// Byte stride between consecutive RH850/U2x Port Groups (`0x40`).
pub const PORT_STRIDE: usize = 0x0040;
/// Maximum supported port group index on RH850/U2x (`0..=35`).
pub const MAX_PORT: u8 = 35;
/// Maximum pin index within a 16-pin port group (`0..=15`).
pub const MAX_PIN: u8 = 15;

/// Port Key-Code Protection Register (`PKCPROT`, `0xFFD9_2F40`).
pub const PKCPROT: usize = 0xFFD9_2F40;
/// Port Write Enable Register (`PWE`, `0xFFD9_2F44`).
pub const PWE: usize = 0xFFD9_2F44;

/// Key-code value enabling writes to `PWE` and protected port registers (`0xA5A5_A501`).
pub const PKCPROT_ENABLE_WRITE: u32 = 0xA5A5_A501;
/// Key-code value disabling writes to `PWE` and protected port registers (`0xA5A5_A500`).
pub const PKCPROT_DISABLE_WRITE: u32 = 0xA5A5_A500;

/// Return the MMIO base address of RH850/U2x port group `P<port>` (`0..=35`).
///
/// # Panics
/// Panics if `port > MAX_PORT` (`35`).
#[inline(always)]
pub const fn port_base(port: u8) -> usize {
    assert!(port <= MAX_PORT, "RH850/U2x port index must be in 0..=35");
    PORT0_BASE + (port as usize) * PORT_STRIDE
}

/// Port Group register byte offsets relative to a port group base address.
pub mod regs {
    /// Port Output Data Register (`Pn`, 16-bit, `+0x00`).
    pub const P: usize = 0x00;
    /// Port Set/Reset Register (`PSRn`, 32-bit atomic set/clear, `+0x04`).
    pub const PSR: usize = 0x04;
    /// Port Not Register (`PNOTn`, 16-bit atomic toggle, `+0x08`).
    pub const PNOT: usize = 0x08;
    /// Port Pin Read Register (`PPRn`, 16-bit input level, `+0x0C`).
    pub const PPR: usize = 0x0C;
    /// Port Mode Register (`PMn`, 16-bit: `1` = input, `0` = output, `+0x10`).
    pub const PM: usize = 0x10;
    /// Port Mode Control Register (`PMCn`, 16-bit: `0` = GPIO, `1` = alt function, `+0x14`).
    pub const PMC: usize = 0x14;
    /// Port Function Control Register (`PFCn`, 16-bit alt bit 0, `+0x18`).
    pub const PFC: usize = 0x18;
    /// Port Function Control Expansion Register (`PFCEn`, 16-bit alt bit 1, `+0x1C`).
    pub const PFCE: usize = 0x1C;
    /// Port Function Control Additional Expansion Register (`PFCAEn`, 16-bit alt bit 2, `+0x20`).
    pub const PFCAE: usize = 0x20;
    /// Port Input Buffer Control Register (`PIBCn`, 16-bit, `+0x24`).
    pub const PIBC: usize = 0x24;
    /// Pull-Up Option Register (`PUn`, 16-bit, `+0x28`).
    pub const PU: usize = 0x28;
    /// Pull-Down Option Register (`PDn`, 16-bit, `+0x2C`).
    pub const PD: usize = 0x2C;
    /// Port Open-Drain Control Register (`PODCn`, 32-bit, `+0x30`).
    pub const PODC: usize = 0x30;
}

/// Error returned by RH850 GPIO pin configuration helpers.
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

/// Pull resistor configuration for an RH850 port pin.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    /// No internal pull resistor.
    None = 0,
    /// Internal pull-up enabled (`PU = 1`).
    Up = 1,
    /// Internal pull-down enabled (`PD = 1`).
    Down = 2,
}

/// 3-bit alternate-function selector (`PFCAE:PFCE:PFC`, `Alt1`..`Alt8`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltFunction {
    /// Alternate function 1 (`PFCAE=0, PFCE=0, PFC=0`).
    Alt1 = 0,
    /// Alternate function 2 (`PFCAE=0, PFCE=0, PFC=1`).
    Alt2 = 1,
    /// Alternate function 3 (`PFCAE=0, PFCE=1, PFC=0`).
    Alt3 = 2,
    /// Alternate function 4 (`PFCAE=0, PFCE=1, PFC=1`).
    Alt4 = 3,
    /// Alternate function 5 (`PFCAE=1, PFCE=0, PFC=0`).
    Alt5 = 4,
    /// Alternate function 6 (`PFCAE=1, PFCE=0, PFC=1`).
    Alt6 = 5,
    /// Alternate function 7 (`PFCAE=1, PFCE=1, PFC=0`).
    Alt7 = 6,
    /// Alternate function 8 (`PFCAE=1, PFCE=1, PFC=1`).
    Alt8 = 7,
}

impl AltFunction {
    /// Return `(pfc_bit, pfce_bit, pfcae_bit)` booleans for this alternate function.
    #[inline(always)]
    pub const fn bits(self) -> (bool, bool, bool) {
        let v = self as u8;
        ((v & 1) != 0, (v & 2) != 0, (v & 4) != 0)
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

/// Encode the 32-bit `PSRn` word to atomically set `pin` (`0..=15`) high.
///
/// Bits `[31:16]` hold the write-enable mask and bits `[15:0]` hold the output value.
#[inline(always)]
pub const fn encode_psr_set(pin: u8) -> u32 {
    let bit = 1u32 << (pin & 0x0F);
    (bit << 16) | bit
}

/// Encode the 32-bit `PSRn` word to atomically clear `pin` (`0..=15`) low.
#[inline(always)]
pub const fn encode_psr_clear(pin: u8) -> u32 {
    let bit = 1u32 << (pin & 0x0F);
    bit << 16
}

/// Encode the 16-bit `PNOTn` word to atomically toggle `pin` (`0..=15`).
#[inline(always)]
pub const fn encode_pnot_toggle(pin: u8) -> u16 {
    1u16 << (pin & 0x0F)
}

/// Scoped RAII guard that unlocks RH850/U2x port key-code write protection
/// (`PKCPROT` + `PWE`) on entry and re-locks it on drop.
///
/// This type is `!Send` and `!Sync` so that a port write-enable acquired on one
/// PE cannot be transferred to another.
#[must_use = "dropping the guard immediately re-locks PKCPROT and clears PWE"]
pub struct PortWriteGuard {
    _not_send: PhantomData<*mut ()>,
}

impl PortWriteGuard {
    /// Unlock `PKCPROT`, write `pwe_mask` to `PWE`, and return a guard that
    /// clears `PWE` and re-locks `PKCPROT` on drop.
    ///
    /// # Safety
    /// Requires RH850/U2x silicon and supervisor privilege to access `PKCPROT` and `PWE`.
    #[inline]
    pub unsafe fn unlock(pwe_mask: u32) -> Self {
        unsafe {
            write_volatile(PKCPROT as *mut u32, PKCPROT_ENABLE_WRITE);
            syncm();
            write_volatile(PWE as *mut u32, pwe_mask);
        }
        syncm();
        syncp();
        Self {
            _not_send: PhantomData,
        }
    }
}

impl Drop for PortWriteGuard {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: The caller upheld the RH850/U2x silicon and supervisor
        // privilege requirements when calling `PortWriteGuard::unlock`.
        unsafe {
            write_volatile(PWE as *mut u32, 0);
            syncm();
            write_volatile(PKCPROT as *mut u32, PKCPROT_DISABLE_WRITE);
        }
        syncm();
        syncp();
    }
}

/// Execute closure `f` with `PKCPROT` unlocked and `PWE` set to `pwe_mask`,
/// re-locking protection when `f` returns or unwinds.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to access `PKCPROT` and `PWE`.
#[inline]
pub unsafe fn with_port_write_enabled<R>(pwe_mask: u32, f: impl FnOnce() -> R) -> R {
    let _guard = unsafe { PortWriteGuard::unlock(pwe_mask) };
    f()
}

/// Descriptor identifying a single RH850/U2x port pin (`P<port>_<pin>`).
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

    /// Construct a [`PortPin`] for `P<port>_<pin>` (`port` in `0..=35`, `pin` in `0..=15`).
    ///
    /// # Panics
    /// Panics if `port > 35`.
    #[inline(always)]
    pub const fn group(port: u8, pin: u8) -> Result<Self, GpioError> {
        Self::new(port_base(port), pin)
    }

    /// Return the MMIO base address of the owning port group.
    #[inline(always)]
    pub const fn port_base(&self) -> usize {
        self.port_base
    }

    /// Return the pin index within the port group (`0..=15`).
    #[inline(always)]
    pub const fn pin(&self) -> u8 {
        self.pin
    }

    /// Configure internal pull-up / pull-down resistors (`PU`, `PD`) for this pin.
    ///
    /// # Safety
    /// `self.port_base` must point to a valid RH850/U2x Port Group MMIO block and
    /// `PKCPROT`/`PWE` must permit writes when required by the target port.
    #[inline]
    pub unsafe fn set_pull(&self, pull: Pull) {
        let mask = 1u16 << self.pin;
        let pu = (self.port_base + regs::PU) as *mut u16;
        let pd = (self.port_base + regs::PD) as *mut u16;
        unsafe {
            let cur_pu = read_volatile(pu);
            let cur_pd = read_volatile(pd);
            match pull {
                Pull::None => {
                    write_volatile(pu, cur_pu & !mask);
                    write_volatile(pd, cur_pd & !mask);
                }
                Pull::Up => {
                    write_volatile(pd, cur_pd & !mask);
                    write_volatile(pu, cur_pu | mask);
                }
                Pull::Down => {
                    write_volatile(pu, cur_pu & !mask);
                    write_volatile(pd, cur_pd | mask);
                }
            }
        }
        syncm();
    }

    /// Configure this pin for peripheral alternate function `alt` (`PMC = 1`,
    /// `PFC`/`PFCE`/`PFCAE` set per `alt`, `PM` set for input or output).
    ///
    /// # Safety
    /// `self.port_base` must point to a valid RH850/U2x Port Group MMIO block and
    /// `PKCPROT`/`PWE` must permit writes to the port configuration registers.
    #[inline]
    pub unsafe fn configure_alt(&self, alt: AltFunction, is_input: bool) {
        let mask = 1u16 << self.pin;
        let (b_pfc, b_pfce, b_pfcae) = alt.bits();
        let pfc = (self.port_base + regs::PFC) as *mut u16;
        let pfce = (self.port_base + regs::PFCE) as *mut u16;
        let pfcae = (self.port_base + regs::PFCAE) as *mut u16;
        let pm = (self.port_base + regs::PM) as *mut u16;
        let pmc = (self.port_base + regs::PMC) as *mut u16;
        unsafe {
            let cur_pfc = read_volatile(pfc);
            write_volatile(
                pfc,
                if b_pfc {
                    cur_pfc | mask
                } else {
                    cur_pfc & !mask
                },
            );
            let cur_pfce = read_volatile(pfce);
            write_volatile(
                pfce,
                if b_pfce {
                    cur_pfce | mask
                } else {
                    cur_pfce & !mask
                },
            );
            let cur_pfcae = read_volatile(pfcae);
            write_volatile(
                pfcae,
                if b_pfcae {
                    cur_pfcae | mask
                } else {
                    cur_pfcae & !mask
                },
            );
            let cur_pm = read_volatile(pm);
            write_volatile(
                pm,
                if is_input {
                    cur_pm | mask
                } else {
                    cur_pm & !mask
                },
            );
            let cur_pmc = read_volatile(pmc);
            write_volatile(pmc, cur_pmc | mask);
        }
        syncm();
        syncp();
    }

    /// Configure this pin as a general-purpose digital output (`PMC = 0`, `PM = 0`)
    /// with initial level `initial_state`.
    ///
    /// # Safety
    /// `self.port_base` must point to a valid RH850/U2x Port Group MMIO block and
    /// `PKCPROT`/`PWE` must permit writes to the port configuration registers.
    #[inline]
    pub unsafe fn into_output(self, initial_state: PinState) -> OutputPin {
        let mask = 1u16 << self.pin;
        let out = OutputPin { pin: self };
        out.set_state(initial_state);
        unsafe {
            let pmc = (self.port_base + regs::PMC) as *mut u16;
            let pm = (self.port_base + regs::PM) as *mut u16;
            write_volatile(pmc, read_volatile(pmc) & !mask);
            write_volatile(pm, read_volatile(pm) & !mask);
        }
        syncm();
        syncp();
        out
    }

    /// Configure this pin as a general-purpose digital input (`PMC = 0`, `PM = 1`, `PIBC = 1`)
    /// with the requested internal `pull` configuration.
    ///
    /// # Safety
    /// `self.port_base` must point to a valid RH850/U2x Port Group MMIO block and
    /// `PKCPROT`/`PWE` must permit writes to the port configuration registers.
    #[inline]
    pub unsafe fn into_input(self, pull: Pull) -> InputPin {
        let mask = 1u16 << self.pin;
        unsafe {
            self.set_pull(pull);
            let pmc = (self.port_base + regs::PMC) as *mut u16;
            let pm = (self.port_base + regs::PM) as *mut u16;
            let pibc = (self.port_base + regs::PIBC) as *mut u16;
            write_volatile(pmc, read_volatile(pmc) & !mask);
            write_volatile(pm, read_volatile(pm) | mask);
            write_volatile(pibc, read_volatile(pibc) | mask);
        }
        syncm();
        syncp();
        InputPin { pin: self }
    }
}

/// Configured RH850/U2x digital output pin using atomic `PSR` and `PNOT` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputPin {
    pin: PortPin,
}

impl OutputPin {
    /// Wrap an already-configured [`PortPin`] as an [`OutputPin`].
    ///
    /// # Safety
    /// The pin must already be configured as a GPIO output in hardware.
    #[inline(always)]
    pub const unsafe fn from_configured(pin: PortPin) -> Self {
        Self { pin }
    }

    /// Return the underlying [`PortPin`] descriptor.
    #[inline(always)]
    pub const fn port_pin(&self) -> PortPin {
        self.pin
    }

    /// Atomically drive the pin high via `PSRn`.
    #[inline(always)]
    pub fn set_high(&self) {
        // SAFETY: `PSR` is a 32-bit atomic set/reset register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::PSR) as *mut u32,
                encode_psr_set(self.pin.pin),
            );
        }
        syncm();
    }

    /// Atomically drive the pin low via `PSRn`.
    #[inline(always)]
    pub fn set_low(&self) {
        // SAFETY: `PSR` is a 32-bit atomic set/reset register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::PSR) as *mut u32,
                encode_psr_clear(self.pin.pin),
            );
        }
        syncm();
    }

    /// Atomically set the pin to `state`.
    #[inline(always)]
    pub fn set_state(&self, state: PinState) {
        match state {
            PinState::Low => self.set_low(),
            PinState::High => self.set_high(),
        }
    }

    /// Atomically toggle the pin output level via `PNOTn`.
    #[inline(always)]
    pub fn toggle(&self) {
        // SAFETY: `PNOT` is a 16-bit atomic toggle register in the validated port block.
        unsafe {
            write_volatile(
                (self.pin.port_base + regs::PNOT) as *mut u16,
                encode_pnot_toggle(self.pin.pin),
            );
        }
        syncm();
    }

    /// Return `true` if the output latch (`Pn`) for this pin is currently high.
    #[inline(always)]
    pub fn is_set_high(&self) -> bool {
        // SAFETY: `P` is a readable 16-bit port output register.
        let p = unsafe { read_volatile((self.pin.port_base + regs::P) as *const u16) };
        (p & (1u16 << self.pin.pin)) != 0
    }

    /// Return `true` if the output latch (`Pn`) for this pin is currently low.
    #[inline(always)]
    pub fn is_set_low(&self) -> bool {
        !self.is_set_high()
    }
}

/// Configured RH850/U2x digital input pin reading from `PPRn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputPin {
    pin: PortPin,
}

impl InputPin {
    /// Wrap an already-configured [`PortPin`] as an [`InputPin`].
    ///
    /// # Safety
    /// The pin must already be configured as a GPIO input with `PIBC = 1`.
    #[inline(always)]
    pub const unsafe fn from_configured(pin: PortPin) -> Self {
        Self { pin }
    }

    /// Return the underlying [`PortPin`] descriptor.
    #[inline(always)]
    pub const fn port_pin(&self) -> PortPin {
        self.pin
    }

    /// Return `true` if the sampled input level (`PPRn`) is high.
    #[inline(always)]
    pub fn is_high(&self) -> bool {
        // SAFETY: `PPR` is a read-only 16-bit port input register.
        let val = unsafe { read_volatile((self.pin.port_base + regs::PPR) as *const u16) };
        (val & (1u16 << self.pin.pin)) != 0
    }

    /// Return `true` if the sampled input level (`PPRn`) is low.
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
