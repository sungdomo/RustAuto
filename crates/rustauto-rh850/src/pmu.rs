//! Unified Performance Monitoring Unit (PMU) driver for Renesas RH850G4MH / RH850/U2B.
//!
//! Extends the 64-bit timestamp counter (`TSCOUNTL`/`TSCOUNTH`/`TSCTRL`, SelID 11)
//! with safe start/stop/reset controls, coherent 64-bit cycle reads, and optional
//! core event counters (`PMCTRL0..3` `SR0..3, 14` / `PMCOUNT0..3` `SR16..19, 14`,
//! SelID 14) with explicit overflow detection.

#[cfg(not(test))]
use crate::{read_sr, sr, syncp, write_sr};

/// `TSCTRL.CEN` (bit 0): 64-bit timestamp counter enable.
pub const TSCTRL_CEN_MASK: u32 = 1 << 0;

/// `PMCTRLn.CEN` (bit 0): Core event counter enable.
pub const PMCTRL_CEN_MASK: u32 = 1 << 0;

/// `PMCTRLn.OVF` (bit 1): Core event counter sticky overflow flag.
pub const PMCTRL_OVF_MASK: u32 = 1 << 1;

/// `PMCTRLn.CND` bit shift (bits `[15:8]`): Event condition selector.
pub const PMCTRL_CND_SHIFT: u32 = 8;

/// `PMCTRLn.CND` bit mask (bits `[15:8]`): Event condition selector mask.
pub const PMCTRL_CND_MASK: u32 = 0xFF << PMCTRL_CND_SHIFT;

/// Number of RH850G4MH / U2B PMU core event counter channels (`0..=3`).
pub const EVENT_CHANNEL_COUNT: usize = 4;

/// Core event counter channel selector (`0..=3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EventChannel {
    /// Core event counter channel 0 (`PMCOUNT0` / `PMCTRL0`).
    Ch0 = 0,
    /// Core event counter channel 1 (`PMCOUNT1` / `PMCTRL1`).
    Ch1 = 1,
    /// Core event counter channel 2 (`PMCOUNT2` / `PMCTRL2`).
    Ch2 = 2,
    /// Core event counter channel 3 (`PMCOUNT3` / `PMCTRL3`).
    Ch3 = 3,
}

impl EventChannel {
    /// All four event channels in index order.
    pub const ALL: [Self; EVENT_CHANNEL_COUNT] = [Self::Ch0, Self::Ch1, Self::Ch2, Self::Ch3];

    /// Zero-based array index (`0..=3`).
    #[inline(always)]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Single-bit channel mask (`1 << self as u8`).
    #[inline(always)]
    pub const fn bit_mask(self) -> u8 {
        1u8 << (self as u8)
    }
}

/// Snapshot of a single RH850 core event counter channel (`PMCOUNTn` + `PMCTRLn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventCounterReading {
    /// 32-bit event count value (`PMCOUNTn`).
    pub count: u32,
    /// `true` if `PMCTRLn.OVF` (bit 1) was set when sampled.
    pub overflowed: bool,
    /// Configured 8-bit event condition code (`PMCTRLn.CND`, bits `[15:8]`).
    pub event_code: u8,
}

impl EventCounterReading {
    /// Decode a raw `(PMCOUNTn, PMCTRLn)` register pair.
    #[inline(always)]
    pub const fn from_raw(count: u32, pmctrl: u32) -> Self {
        Self {
            count,
            overflowed: (pmctrl & PMCTRL_OVF_MASK) != 0,
            event_code: ((pmctrl & PMCTRL_CND_MASK) >> PMCTRL_CND_SHIFT) as u8,
        }
    }
}

/// Overflow-aware difference for a single core event counter channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventCounterDelta {
    /// Elapsed event count, or `None` if the channel overflowed or regressed.
    pub count: Option<u32>,
    /// `true` if `PMCTRLn.OVF` was set at either endpoint or the counter regressed.
    pub overflowed: bool,
    /// Configured event code from the end snapshot.
    pub event_code: u8,
}

/// Unified RH850 PMU snapshot reporting 64-bit cycle count and optional core event counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmuSnapshot {
    /// Coherent 64-bit cycle count (`TSCOUNTH:TSCOUNTL`).
    pub cycles: u64,
    /// Optional readings for core event channels `0..=3`.
    pub events: [Option<EventCounterReading>; EVENT_CHANNEL_COUNT],
}

impl PmuSnapshot {
    /// Return `true` if any sampled core event counter reported an overflow.
    #[inline(always)]
    pub const fn any_event_overflowed(&self) -> bool {
        let mut i = 0;
        while i < EVENT_CHANNEL_COUNT {
            if let Some(ev) = self.events[i]
                && ev.overflowed
            {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Compute an overflow-checked delta between an earlier `start` snapshot and `self`.
    #[inline]
    pub const fn checked_delta(&self, start: &Self) -> PmuDelta {
        let cycles_overflowed = self.cycles < start.cycles;
        let cycles = if cycles_overflowed {
            None
        } else {
            Some(self.cycles - start.cycles)
        };

        let mut events = [None; EVENT_CHANNEL_COUNT];
        let mut i = 0;
        while i < EVENT_CHANNEL_COUNT {
            events[i] = match (start.events[i], self.events[i]) {
                (Some(s), Some(e)) => {
                    let overflowed = s.overflowed || e.overflowed || e.count < s.count;
                    let count = if overflowed {
                        None
                    } else {
                        Some(e.count - s.count)
                    };
                    Some(EventCounterDelta {
                        count,
                        overflowed,
                        event_code: e.event_code,
                    })
                }
                _ => None,
            };
            i += 1;
        }

        PmuDelta {
            cycles,
            cycles_overflowed,
            events,
        }
    }
}

/// Overflow-aware difference between two [`PmuSnapshot`] readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmuDelta {
    /// Elapsed 64-bit cycles, or `None` if `TSCOUNT` regressed/wrapped.
    pub cycles: Option<u64>,
    /// `true` if `TSCOUNT` regressed between `start` and `end`.
    pub cycles_overflowed: bool,
    /// Per-channel deltas for channels present in both snapshots.
    pub events: [Option<EventCounterDelta>; EVENT_CHANNEL_COUNT],
}

impl PmuDelta {
    /// Return `true` if neither the cycle counter nor any sampled event counter overflowed.
    #[inline(always)]
    pub const fn is_valid(&self) -> bool {
        if self.cycles_overflowed {
            return false;
        }
        let mut i = 0;
        while i < EVENT_CHANNEL_COUNT {
            if let Some(ev) = self.events[i]
                && ev.overflowed
            {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// Low-level register backend abstraction for RH850 SelID 11 (`TS*`) and SelID 14 (`PM*`) PMU registers.
pub trait PmuRegs {
    /// Read `TSCOUNTL` (`SR0, 11`).
    fn read_tscountl(&mut self) -> u32;
    /// Write `TSCOUNTL` (`SR0, 11`).
    fn write_tscountl(&mut self, val: u32);
    /// Read `TSCOUNTH` (`SR1, 11`).
    fn read_tscounth(&mut self) -> u32;
    /// Write `TSCOUNTH` (`SR1, 11`).
    fn write_tscounth(&mut self, val: u32);
    /// Read `TSCTRL` (`SR2, 11`).
    fn read_tsctrl(&mut self) -> u32;
    /// Write `TSCTRL` (`SR2, 11`).
    fn write_tsctrl(&mut self, val: u32);
    /// Read `PMCOUNTn` for `channel`.
    fn read_pmcount(&mut self, channel: EventChannel) -> u32;
    /// Write `PMCOUNTn` for `channel`.
    fn write_pmcount(&mut self, channel: EventChannel, val: u32);
    /// Read `PMCTRLn` for `channel`.
    fn read_pmctrl(&mut self, channel: EventChannel) -> u32;
    /// Write `PMCTRLn` for `channel`.
    fn write_pmctrl(&mut self, channel: EventChannel, val: u32);
    /// Synchronize the instruction pipeline (`syncp`).
    fn syncp(&mut self);
    /// Read the current Processor Element identifier (`PEID & 0x7`). Defaults to `0`.
    fn read_pe_id(&mut self) -> u16 {
        0
    }
}

/// Typed RH850 PMU controller parameterized over a [`PmuRegs`] backend.
pub struct PmuController<R: PmuRegs> {
    regs: R,
}

impl<R: PmuRegs> PmuController<R> {
    /// Create a new controller wrapping `regs`.
    #[inline(always)]
    pub const fn new(regs: R) -> Self {
        Self { regs }
    }

    /// Borrow the underlying register backend.
    #[inline(always)]
    pub const fn regs(&self) -> &R {
        &self.regs
    }

    /// Mutably borrow the underlying register backend.
    #[inline(always)]
    pub fn regs_mut(&mut self) -> &mut R {
        &mut self.regs
    }

    /// Consume the controller and return the underlying register backend.
    #[inline(always)]
    pub fn into_inner(self) -> R {
        self.regs
    }

    /// Start the 64-bit timestamp counter (`TSCTRL.CEN = 1` + `syncp`).
    #[inline]
    pub fn start(&mut self) {
        let ctrl = self.regs.read_tsctrl();
        self.regs.write_tsctrl(ctrl | TSCTRL_CEN_MASK);
        self.regs.syncp();
    }

    /// Stop the 64-bit timestamp counter (`TSCTRL.CEN = 0` + `syncp`).
    #[inline]
    pub fn stop(&mut self) {
        let ctrl = self.regs.read_tsctrl();
        self.regs.write_tsctrl(ctrl & !TSCTRL_CEN_MASK);
        self.regs.syncp();
    }

    /// Return `true` if `TSCTRL.CEN` is currently set.
    #[inline]
    pub fn is_running(&mut self) -> bool {
        (self.regs.read_tsctrl() & TSCTRL_CEN_MASK) != 0
    }

    /// Stop the timestamp counter, zero `TSCOUNTL`/`TSCOUNTH`, and issue `syncp`.
    #[inline]
    pub fn reset(&mut self) {
        self.stop();
        self.regs.write_tscountl(0);
        self.regs.write_tscounth(0);
        self.regs.syncp();
    }

    /// Stop the timestamp counter, zero `TSCOUNTL`/`TSCOUNTH`, and restart it.
    #[inline]
    pub fn reset_and_start(&mut self) {
        self.reset();
        self.start();
    }

    /// Read the 64-bit timestamp counter (`TSCOUNTH:TSCOUNTL`) coherently,
    /// retrying if the upper 32-bit word rolls over during the read.
    #[inline]
    pub fn read_cycles(&mut self) -> u64 {
        loop {
            let hi1 = self.regs.read_tscounth();
            let lo = self.regs.read_tscountl();
            let hi2 = self.regs.read_tscounth();
            if hi1 == hi2 {
                return ((hi1 as u64) << 32) | (lo as u64);
            }
        }
    }

    /// Configure a core event counter channel with `event_code`, clearing its
    /// count and sticky overflow flag while leaving it disabled.
    #[inline]
    pub fn configure_event(&mut self, channel: EventChannel, event_code: u8) {
        self.regs.write_pmctrl(channel, 0);
        self.regs.write_pmcount(channel, 0);
        let ctrl = (u32::from(event_code) << PMCTRL_CND_SHIFT) & PMCTRL_CND_MASK;
        self.regs.write_pmctrl(channel, ctrl);
        self.regs.syncp();
    }

    /// Enable counting on `channel` (`PMCTRLn.CEN = 1` + `syncp`).
    #[inline]
    pub fn enable_event(&mut self, channel: EventChannel) {
        let ctrl = self.regs.read_pmctrl(channel);
        self.regs.write_pmctrl(channel, ctrl | PMCTRL_CEN_MASK);
        self.regs.syncp();
    }

    /// Disable counting on `channel` (`PMCTRLn.CEN = 0` + `syncp`).
    #[inline]
    pub fn disable_event(&mut self, channel: EventChannel) {
        let ctrl = self.regs.read_pmctrl(channel);
        self.regs.write_pmctrl(channel, ctrl & !PMCTRL_CEN_MASK);
        self.regs.syncp();
    }

    /// Stop `channel`, zero `PMCOUNTn`, and clear its sticky overflow flag (`PMCTRLn.OVF`).
    #[inline]
    pub fn reset_event(&mut self, channel: EventChannel) {
        let ctrl = self.regs.read_pmctrl(channel);
        let cleared = ctrl & !(PMCTRL_CEN_MASK | PMCTRL_OVF_MASK);
        self.regs.write_pmctrl(channel, cleared);
        self.regs.write_pmcount(channel, 0);
        self.regs.syncp();
    }

    /// Capture a cycle-only [`PmuSnapshot`] with coherent 64-bit `TSCOUNT`.
    #[inline]
    pub fn snapshot(&mut self) -> PmuSnapshot {
        PmuSnapshot {
            cycles: self.read_cycles(),
            events: [None; EVENT_CHANNEL_COUNT],
        }
    }

    /// Capture a [`PmuSnapshot`] including 64-bit cycles and any core event
    /// channels selected by `channel_mask` (bit `0..=3` corresponds to `Ch0..=Ch3`).
    #[inline]
    pub fn snapshot_with_events(&mut self, channel_mask: u8) -> PmuSnapshot {
        let cycles = self.read_cycles();
        let mut events = [None; EVENT_CHANNEL_COUNT];
        for ch in EventChannel::ALL {
            if (channel_mask & ch.bit_mask()) != 0 {
                let count = self.regs.read_pmcount(ch);
                let ctrl = self.regs.read_pmctrl(ch);
                events[ch.index()] = Some(EventCounterReading::from_raw(count, ctrl));
            }
        }
        PmuSnapshot { cycles, events }
    }

    /// Read a single core event counter channel (`PMCOUNTn` + `PMCTRLn`).
    #[inline]
    pub fn read_event(&mut self, channel: EventChannel) -> EventCounterReading {
        let count = self.regs.read_pmcount(channel);
        let ctrl = self.regs.read_pmctrl(channel);
        EventCounterReading::from_raw(count, ctrl)
    }

    /// Read the current Processor Element identifier (`PEID & 0x7`).
    #[inline]
    pub fn pe_id(&mut self) -> u16 {
        self.regs.read_pe_id()
    }
}

/// [`rustauto_profile::timing::CycleSource`] adapter backed by a [`PmuController`]
/// over any [`PmuRegs`] implementation.
///
/// Reports coherent 64-bit `TSCOUNTH:TSCOUNTL` cycles and `PEID`, with an
/// optional core event counter channel (`EventChannel`) for retired instruction
/// counts and overflow detection.
#[cfg(feature = "profile")]
pub struct PmuCycleSource<R: PmuRegs> {
    controller: core::cell::RefCell<PmuController<R>>,
    instruction_channel: Option<EventChannel>,
}

#[cfg(feature = "profile")]
impl<R: PmuRegs> PmuCycleSource<R> {
    /// Wrap a [`PmuRegs`] backend as a cycle-only [`rustauto_profile::timing::CycleSource`].
    #[inline(always)]
    pub const fn new(regs: R) -> Self {
        Self {
            controller: core::cell::RefCell::new(PmuController::new(regs)),
            instruction_channel: None,
        }
    }

    /// Wrap a [`PmuRegs`] backend as a [`rustauto_profile::timing::CycleSource`]
    /// using `channel` (`PMCOUNTn` / `PMCTRLn.OVF`) for instruction counts and
    /// overflow reporting.
    #[inline(always)]
    pub const fn with_instruction_channel(regs: R, channel: EventChannel) -> Self {
        Self {
            controller: core::cell::RefCell::new(PmuController::new(regs)),
            instruction_channel: Some(channel),
        }
    }

    /// Execute `f` with mutable access to the underlying [`PmuRegs`] backend.
    #[inline]
    pub fn with_regs_mut<T>(&self, f: impl FnOnce(&mut R) -> T) -> T {
        let mut ctrl = self.controller.borrow_mut();
        f(ctrl.regs_mut())
    }

    /// Consume this adapter and return the underlying [`PmuRegs`] backend.
    #[inline(always)]
    pub fn into_inner(self) -> R {
        self.controller.into_inner().into_inner()
    }
}

#[cfg(feature = "profile")]
impl<R: PmuRegs> rustauto_profile::timing::CycleSource for PmuCycleSource<R> {
    #[inline]
    fn read_cycles(&self) -> u64 {
        self.controller.borrow_mut().read_cycles()
    }

    #[inline]
    fn read_instructions(&self) -> u64 {
        match self.instruction_channel {
            Some(ch) => u64::from(self.controller.borrow_mut().read_event(ch).count),
            None => 0,
        }
    }

    #[inline]
    fn overflowed(&self) -> bool {
        match self.instruction_channel {
            Some(ch) => self.controller.borrow_mut().read_event(ch).overflowed,
            None => false,
        }
    }

    #[inline]
    fn core_id(&self) -> u16 {
        self.controller.borrow_mut().pe_id()
    }
}

/// Hardware [`rustauto_profile::timing::CycleSource`] backed by RH850 coherent
/// 64-bit `TSCOUNTH:TSCOUNTL` and `PEID`, with an optional event channel for
/// retired instruction counts.
///
/// Safe to construct in `static` items and pass directly to
/// `SpanRingBuffer::enter_span`.
#[cfg(all(feature = "profile", not(test)))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PmuClock {
    instruction_channel: Option<EventChannel>,
}

#[cfg(all(feature = "profile", not(test)))]
impl PmuClock {
    /// Create a cycle-only RH850 hardware PMU clock adapter.
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            instruction_channel: None,
        }
    }

    /// Create an RH850 hardware PMU clock adapter that reads retired instructions
    /// and overflow status from `channel`.
    #[inline(always)]
    pub const fn with_instruction_channel(channel: EventChannel) -> Self {
        Self {
            instruction_channel: Some(channel),
        }
    }
}

#[cfg(all(feature = "profile", not(test)))]
impl rustauto_profile::timing::CycleSource for PmuClock {
    #[inline]
    fn read_cycles(&self) -> u64 {
        read_cycles()
    }

    #[inline]
    fn read_instructions(&self) -> u64 {
        match self.instruction_channel {
            Some(ch) => u64::from(PmuController::new(HardwarePmu).read_event(ch).count),
            None => 0,
        }
    }

    #[inline]
    fn overflowed(&self) -> bool {
        match self.instruction_channel {
            Some(ch) => PmuController::new(HardwarePmu).read_event(ch).overflowed,
            None => false,
        }
    }

    #[inline]
    fn core_id(&self) -> u16 {
        PmuController::new(HardwarePmu).pe_id()
    }
}

/// Zero-sized hardware PMU backend using RH850 `stsr`/`ldsr` (`read_sr`/`write_sr`) and `syncp`.
#[cfg(not(test))]
struct HardwarePmu;

#[cfg(not(test))]
impl PmuRegs for HardwarePmu {
    #[inline(always)]
    fn read_tscountl(&mut self) -> u32 {
        // SAFETY: `TSCOUNTL` (`SR0, 11`) is readable in UM and SV modes per RH850/U2B HW UM.
        unsafe { read_sr::<{ sr::id::TSCOUNTL }>() }
    }

    #[inline(always)]
    fn write_tscountl(&mut self, val: u32) {
        // SAFETY: Updates the PMU timestamp counter low word.
        unsafe { write_sr::<{ sr::id::TSCOUNTL }>(val) }
    }

    #[inline(always)]
    fn read_tscounth(&mut self) -> u32 {
        // SAFETY: `TSCOUNTH` (`SR1, 11`) is readable in UM and SV modes per RH850/U2B HW UM.
        unsafe { read_sr::<{ sr::id::TSCOUNTH }>() }
    }

    #[inline(always)]
    fn write_tscounth(&mut self, val: u32) {
        // SAFETY: Updates the PMU timestamp counter high word.
        unsafe { write_sr::<{ sr::id::TSCOUNTH }>(val) }
    }

    #[inline(always)]
    fn read_tsctrl(&mut self) -> u32 {
        // SAFETY: Reads `TSCTRL` (`SR2, 11`) PMU control state.
        unsafe { read_sr::<{ sr::id::TSCTRL }>() }
    }

    #[inline(always)]
    fn write_tsctrl(&mut self, val: u32) {
        // SAFETY: Updates `TSCTRL` (`SR2, 11`) enable bit.
        unsafe { write_sr::<{ sr::id::TSCTRL }>(val) }
    }

    #[inline(always)]
    fn read_pmcount(&mut self, channel: EventChannel) -> u32 {
        // SAFETY: Reads SelID 14 `PMCOUNTn` (`SR16..19, 14`) counter register.
        unsafe {
            match channel {
                EventChannel::Ch0 => read_sr::<{ sr::id::PMCOUNT0 }>(),
                EventChannel::Ch1 => read_sr::<{ sr::id::PMCOUNT1 }>(),
                EventChannel::Ch2 => read_sr::<{ sr::id::PMCOUNT2 }>(),
                EventChannel::Ch3 => read_sr::<{ sr::id::PMCOUNT3 }>(),
            }
        }
    }

    #[inline(always)]
    fn write_pmcount(&mut self, channel: EventChannel, val: u32) {
        // SAFETY: Writes SelID 14 `PMCOUNTn` (`SR16..19, 14`) counter register.
        unsafe {
            match channel {
                EventChannel::Ch0 => write_sr::<{ sr::id::PMCOUNT0 }>(val),
                EventChannel::Ch1 => write_sr::<{ sr::id::PMCOUNT1 }>(val),
                EventChannel::Ch2 => write_sr::<{ sr::id::PMCOUNT2 }>(val),
                EventChannel::Ch3 => write_sr::<{ sr::id::PMCOUNT3 }>(val),
            }
        }
    }

    #[inline(always)]
    fn read_pmctrl(&mut self, channel: EventChannel) -> u32 {
        // SAFETY: Reads SelID 14 `PMCTRLn` (`SR0..3, 14`) control/status register.
        unsafe {
            match channel {
                EventChannel::Ch0 => read_sr::<{ sr::id::PMCTRL0 }>(),
                EventChannel::Ch1 => read_sr::<{ sr::id::PMCTRL1 }>(),
                EventChannel::Ch2 => read_sr::<{ sr::id::PMCTRL2 }>(),
                EventChannel::Ch3 => read_sr::<{ sr::id::PMCTRL3 }>(),
            }
        }
    }

    #[inline(always)]
    fn write_pmctrl(&mut self, channel: EventChannel, val: u32) {
        // SAFETY: Writes SelID 14 `PMCTRLn` (`SR0..3, 14`) control/status register.
        unsafe {
            match channel {
                EventChannel::Ch0 => write_sr::<{ sr::id::PMCTRL0 }>(val),
                EventChannel::Ch1 => write_sr::<{ sr::id::PMCTRL1 }>(val),
                EventChannel::Ch2 => write_sr::<{ sr::id::PMCTRL2 }>(val),
                EventChannel::Ch3 => write_sr::<{ sr::id::PMCTRL3 }>(val),
            }
        }
    }

    #[inline(always)]
    fn syncp(&mut self) {
        syncp();
    }

    #[inline(always)]
    fn read_pe_id(&mut self) -> u16 {
        // SAFETY: `PEID` (`SR0, 2`) identifies the executing RH850 Processor Element.
        u16::from(unsafe { crate::smp::current_pe_id() })
    }
}

/// Start the RH850 64-bit PMU timestamp counter (`TSCTRL.CEN = 1` + `syncp`).
///
/// # Safety
/// Executes privileged `ldsr` writes to `TSCTRL` (`SR2, 11`); caller must be in
/// supervisor mode and ensure no concurrent modification of the PMU registers.
#[cfg(not(test))]
#[inline]
pub unsafe fn start() {
    PmuController::new(HardwarePmu).start();
}

/// Stop the RH850 64-bit PMU timestamp counter (`TSCTRL.CEN = 0` + `syncp`).
///
/// # Safety
/// Executes privileged `ldsr` writes to `TSCTRL` (`SR2, 11`); caller must be in
/// supervisor mode and ensure no concurrent modification of the PMU registers.
#[cfg(not(test))]
#[inline]
pub unsafe fn stop() {
    PmuController::new(HardwarePmu).stop();
}

/// Return `true` if the RH850 64-bit PMU timestamp counter is currently enabled.
#[cfg(not(test))]
#[inline]
pub fn is_running() -> bool {
    PmuController::new(HardwarePmu).is_running()
}

/// Stop the timestamp counter, zero `TSCOUNTL`/`TSCOUNTH`, and issue `syncp`.
///
/// # Safety
/// Executes privileged `ldsr` writes to `TSCTRL`/`TSCOUNTL`/`TSCOUNTH` (SelID 11);
/// caller must be in supervisor mode and coordinate resets with active observers.
#[cfg(not(test))]
#[inline]
pub unsafe fn reset() {
    PmuController::new(HardwarePmu).reset();
}

/// Stop the timestamp counter, zero `TSCOUNTL`/`TSCOUNTH`, and restart counting.
///
/// # Safety
/// Executes privileged `ldsr` writes to `TSCTRL`/`TSCOUNTL`/`TSCOUNTH` (SelID 11);
/// caller must be in supervisor mode and coordinate resets with active observers.
#[cfg(not(test))]
#[inline]
pub unsafe fn reset_and_start() {
    PmuController::new(HardwarePmu).reset_and_start();
}

/// Read the coherent 64-bit cycle count (`TSCOUNTH:TSCOUNTL`).
#[cfg(not(test))]
#[inline]
pub fn read_cycles() -> u64 {
    PmuController::new(HardwarePmu).read_cycles()
}

/// Configure a core event counter channel (`Ch0..=Ch3`) with `event_code`.
///
/// # Safety
/// Executes privileged `ldsr` writes to `PMCTRLn`/`PMCOUNTn` (SelID 14); caller
/// must be in supervisor mode and ensure exclusive ownership of `channel`.
#[cfg(not(test))]
#[inline]
pub unsafe fn configure_event(channel: EventChannel, event_code: u8) {
    PmuController::new(HardwarePmu).configure_event(channel, event_code);
}

/// Enable a core event counter channel (`PMCTRLn.CEN = 1` + `syncp`).
///
/// # Safety
/// Executes privileged `ldsr` writes to `PMCTRLn` (SelID 14); caller must be in
/// supervisor mode and ensure exclusive ownership of `channel`.
#[cfg(not(test))]
#[inline]
pub unsafe fn enable_event(channel: EventChannel) {
    PmuController::new(HardwarePmu).enable_event(channel);
}

/// Disable a core event counter channel (`PMCTRLn.CEN = 0` + `syncp`).
///
/// # Safety
/// Executes privileged `ldsr` writes to `PMCTRLn` (SelID 14); caller must be in
/// supervisor mode and ensure exclusive ownership of `channel`.
#[cfg(not(test))]
#[inline]
pub unsafe fn disable_event(channel: EventChannel) {
    PmuController::new(HardwarePmu).disable_event(channel);
}

/// Stop and zero a core event counter channel, clearing its sticky overflow flag.
///
/// # Safety
/// Executes privileged `ldsr` writes to `PMCTRLn`/`PMCOUNTn` (SelID 14); caller
/// must be in supervisor mode and ensure exclusive ownership of `channel`.
#[cfg(not(test))]
#[inline]
pub unsafe fn reset_event(channel: EventChannel) {
    PmuController::new(HardwarePmu).reset_event(channel);
}

/// Capture a cycle-only [`PmuSnapshot`] from the 64-bit timestamp counter.
#[cfg(not(test))]
#[inline]
pub fn snapshot() -> PmuSnapshot {
    PmuController::new(HardwarePmu).snapshot()
}

/// Capture a [`PmuSnapshot`] with 64-bit cycles and core event channels selected by `channel_mask`.
#[cfg(not(test))]
#[inline]
pub fn snapshot_with_events(channel_mask: u8) -> PmuSnapshot {
    PmuController::new(HardwarePmu).snapshot_with_events(channel_mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RegOp {
        ReadTsCtrl,
        WriteTsCtrl(u32),
        WriteTsCountL(u32),
        WriteTsCountH(u32),
        ReadTsCountL,
        ReadTsCountH,
        ReadPmCount(EventChannel),
        WritePmCount(EventChannel, u32),
        ReadPmCtrl(EventChannel),
        WritePmCtrl(EventChannel, u32),
        Syncp,
    }

    struct MockPmuRegs {
        tsctrl: u32,
        tscountl_seq: [u32; 4],
        tscounth_seq: [u32; 4],
        tscountl_idx: usize,
        tscounth_idx: usize,
        pmcount: [u32; EVENT_CHANNEL_COUNT],
        pmctrl: [u32; EVENT_CHANNEL_COUNT],
        pe_id: u16,
        ops: [Option<RegOp>; 32],
        op_len: usize,
    }

    impl MockPmuRegs {
        const fn new() -> Self {
            Self {
                tsctrl: 0,
                tscountl_seq: [0; 4],
                tscounth_seq: [0; 4],
                tscountl_idx: 0,
                tscounth_idx: 0,
                pmcount: [0; EVENT_CHANNEL_COUNT],
                pmctrl: [0; EVENT_CHANNEL_COUNT],
                pe_id: 0,
                ops: [None; 32],
                op_len: 0,
            }
        }

        fn push(&mut self, op: RegOp) {
            assert!(self.op_len < self.ops.len(), "mock op log overflow");
            self.ops[self.op_len] = Some(op);
            self.op_len += 1;
        }

        fn log(&self) -> &[Option<RegOp>] {
            &self.ops[..self.op_len]
        }
    }

    impl PmuRegs for MockPmuRegs {
        fn read_tscountl(&mut self) -> u32 {
            self.push(RegOp::ReadTsCountL);
            let val = self.tscountl_seq[self.tscountl_idx.min(3)];
            self.tscountl_idx += 1;
            val
        }
        fn write_tscountl(&mut self, val: u32) {
            self.push(RegOp::WriteTsCountL(val));
            self.tscountl_seq = [val; 4];
            self.tscountl_idx = 0;
        }
        fn read_tscounth(&mut self) -> u32 {
            self.push(RegOp::ReadTsCountH);
            let val = self.tscounth_seq[self.tscounth_idx.min(3)];
            self.tscounth_idx += 1;
            val
        }
        fn write_tscounth(&mut self, val: u32) {
            self.push(RegOp::WriteTsCountH(val));
            self.tscounth_seq = [val; 4];
            self.tscounth_idx = 0;
        }
        fn read_tsctrl(&mut self) -> u32 {
            self.push(RegOp::ReadTsCtrl);
            self.tsctrl
        }
        fn write_tsctrl(&mut self, val: u32) {
            self.push(RegOp::WriteTsCtrl(val));
            self.tsctrl = val;
        }
        fn read_pmcount(&mut self, channel: EventChannel) -> u32 {
            self.push(RegOp::ReadPmCount(channel));
            self.pmcount[channel.index()]
        }
        fn write_pmcount(&mut self, channel: EventChannel, val: u32) {
            self.push(RegOp::WritePmCount(channel, val));
            self.pmcount[channel.index()] = val;
        }
        fn read_pmctrl(&mut self, channel: EventChannel) -> u32 {
            self.push(RegOp::ReadPmCtrl(channel));
            self.pmctrl[channel.index()]
        }
        fn write_pmctrl(&mut self, channel: EventChannel, val: u32) {
            self.push(RegOp::WritePmCtrl(channel, val));
            self.pmctrl[channel.index()] = val;
        }
        fn syncp(&mut self) {
            self.push(RegOp::Syncp);
        }
        fn read_pe_id(&mut self) -> u16 {
            self.pe_id & 0x7
        }
    }

    #[test]
    fn read_cycles_retries_on_upper_word_rollover() {
        let mut regs = MockPmuRegs::new();
        // First read observes hi1=1, lo=0xFFFF_FFFF, hi2=2 (torn!) -> retry
        // Second read observes hi1=2, lo=0x0000_0005, hi2=2 (coherent!)
        regs.tscounth_seq = [1, 2, 2, 2];
        regs.tscountl_seq = [0xFFFF_FFFF, 0x0000_0005, 0, 0];

        let mut pmu = PmuController::new(regs);
        let cycles = pmu.read_cycles();
        assert_eq!(cycles, (2u64 << 32) | 5);
        assert_eq!(
            pmu.regs().log(),
            &[
                Some(RegOp::ReadTsCountH),
                Some(RegOp::ReadTsCountL),
                Some(RegOp::ReadTsCountH),
                Some(RegOp::ReadTsCountH),
                Some(RegOp::ReadTsCountL),
                Some(RegOp::ReadTsCountH),
            ]
        );
    }

    #[test]
    fn reset_and_start_sequences_tsctrl_and_counts() {
        let mut regs = MockPmuRegs::new();
        regs.tsctrl = TSCTRL_CEN_MASK;
        let mut pmu = PmuController::new(regs);

        pmu.reset_and_start();
        assert!(pmu.is_running());
        assert_eq!(
            pmu.regs().log(),
            &[
                Some(RegOp::ReadTsCtrl),
                Some(RegOp::WriteTsCtrl(0)),
                Some(RegOp::Syncp),
                Some(RegOp::WriteTsCountL(0)),
                Some(RegOp::WriteTsCountH(0)),
                Some(RegOp::Syncp),
                Some(RegOp::ReadTsCtrl),
                Some(RegOp::WriteTsCtrl(TSCTRL_CEN_MASK)),
                Some(RegOp::Syncp),
                Some(RegOp::ReadTsCtrl),
            ]
        );
    }

    #[test]
    fn snapshot_with_events_and_overflow_delta_detection() {
        let mut regs = MockPmuRegs::new();
        regs.tscounth_seq = [0x10; 4];
        regs.tscountl_seq = [0x1000; 4];
        let mut pmu = PmuController::new(regs);

        pmu.configure_event(EventChannel::Ch0, 0x10);
        pmu.enable_event(EventChannel::Ch0);
        pmu.configure_event(EventChannel::Ch2, 0x24);
        pmu.enable_event(EventChannel::Ch2);

        let mask = EventChannel::Ch0.bit_mask() | EventChannel::Ch2.bit_mask();
        let start = pmu.snapshot_with_events(mask);
        assert_eq!(start.cycles, (0x10u64 << 32) | 0x1000);
        assert!(!start.any_event_overflowed());
        assert_eq!(start.events[0].unwrap().event_code, 0x10);
        assert!(start.events[1].is_none());
        assert_eq!(start.events[2].unwrap().event_code, 0x24);

        // Advance cycles and event counters; set OVF on Ch2.
        let mut regs = pmu.into_inner();
        regs.tscountl_seq = [0x1500; 4];
        regs.tscountl_idx = 0;
        regs.tscounth_idx = 0;
        regs.pmcount[0] = 900;
        regs.pmcount[2] = 42;
        regs.pmctrl[2] |= PMCTRL_OVF_MASK;

        let mut pmu = PmuController::new(regs);
        let end = pmu.snapshot_with_events(mask);
        assert!(end.any_event_overflowed());

        let delta = end.checked_delta(&start);
        assert!(!delta.is_valid());
        assert_eq!(delta.cycles, Some(0x500));
        assert!(!delta.cycles_overflowed);
        assert_eq!(delta.events[0].unwrap().count, Some(900));
        assert!(!delta.events[0].unwrap().overflowed);
        assert_eq!(delta.events[2].unwrap().count, None);
        assert!(delta.events[2].unwrap().overflowed);
    }

    #[cfg(feature = "profile")]
    #[test]
    fn pmu_cycle_source_reports_64bit_cycles_optional_events_and_pe_id() {
        use rustauto_profile::timing::{
            CycleSource, SPAN_RECORD_SIZE, SpanRecord, SpanRingBuffer, TRACE_HEADER_SIZE, TraceArch,
        };

        // 1. Cycle-only mode with torn-read retry and PEID reporting.
        let mut regs = MockPmuRegs::new();
        regs.tscounth_seq = [1, 2, 2, 2];
        regs.tscountl_seq = [0xFFFF_FFFF, 0x0000_0010, 0, 0];
        regs.pe_id = 2;
        let cycle_only = PmuCycleSource::new(regs);

        assert_eq!(cycle_only.read_cycles(), (2u64 << 32) | 0x10);
        assert_eq!(cycle_only.read_instructions(), 0);
        assert!(!cycle_only.overflowed());
        assert_eq!(cycle_only.core_id(), 2);

        // 2. Instruction-channel mode integrated with SpanRingBuffer::enter_span.
        let mut ev_regs = MockPmuRegs::new();
        ev_regs.tscounth_seq = [0x10; 4];
        ev_regs.tscountl_seq = [0x1000; 4];
        ev_regs.pmcount[EventChannel::Ch1.index()] = 500;
        ev_regs.pe_id = 1;
        let ev_clock = PmuCycleSource::with_instruction_channel(ev_regs, EventChannel::Ch1);

        let ring: SpanRingBuffer<4> = SpanRingBuffer::new(TraceArch::Rh850, 400_000_000);
        {
            let _guard = ring.enter_span(0x0001_0000, &ev_clock);
            ev_clock.with_regs_mut(|r| {
                r.tscountl_seq = [0x1400; 4];
                r.tscountl_idx = 0;
                r.tscounth_idx = 0;
                r.pmcount[EventChannel::Ch1.index()] = 850;
            });
        }
        {
            let _guard = ring.enter_span(0x0001_0200, &ev_clock);
            ev_clock.with_regs_mut(|r| {
                r.tscountl_seq = [0x1600; 4];
                r.tscountl_idx = 0;
                r.tscounth_idx = 0;
                r.pmcount[EventChannel::Ch1.index()] = 900;
                r.pmctrl[EventChannel::Ch1.index()] |= PMCTRL_OVF_MASK;
            });
        }

        let mut buf = [0u8; TRACE_HEADER_SIZE + 2 * SPAN_RECORD_SIZE];
        let written = ring.write_buffer(&mut buf).unwrap();
        assert_eq!(written, buf.len());

        let ok_rec = SpanRecord::from_le_bytes(
            buf[TRACE_HEADER_SIZE..TRACE_HEADER_SIZE + SPAN_RECORD_SIZE]
                .try_into()
                .unwrap(),
        );
        assert_eq!(ok_rec.core_id, 1);
        assert!(!ok_rec.overflowed());
        assert_eq!(ok_rec.checked_duration_cycles(), Some(0x400));
        assert_eq!(ok_rec.instructions, 350);

        let ovf_rec = SpanRecord::from_le_bytes(
            buf[TRACE_HEADER_SIZE + SPAN_RECORD_SIZE..]
                .try_into()
                .unwrap(),
        );
        assert_eq!(ovf_rec.core_id, 1);
        assert!(ovf_rec.overflowed());
        assert_eq!(ovf_rec.checked_duration_cycles(), None);
        assert_eq!(ovf_rec.instructions, 0);
    }
}
