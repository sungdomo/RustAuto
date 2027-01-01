//! Safe Performance Monitoring Unit (PMU) counter driver for Infineon TriCore
//! TC1.6.2 / TC1.8 (AURIX TC3xx / TC4xx).
//!
//! Wraps the Core Special Function Registers `CCTRL` (`0xFC00`), `CCNT`
//! (`0xFC04`), and `ICNT` (`0xFC08`) with pipeline synchronization (`isync`)
//! and explicit 31-bit sticky-overflow (`SO`, bit 31) detection so callers
//! never silently observe wrapped cycle or instruction deltas.

#[cfg(not(test))]
use crate::{csfr, isync, mfcr, mtcr};

/// `CCTRL.CM` (bit 0): Counter Mode (`0` = normal, `1` = single-step/debug).
pub const CCTRL_CM_MASK: u32 = 1 << 0;

/// `CCTRL.CE` (bit 1): Count Enable (`1` = counters running, `0` = stopped).
pub const CCTRL_CE_MASK: u32 = 1 << 1;

/// `CCTRL.M1` bit shift (bits `[4:2]`): Multi-count 1 event select.
pub const CCTRL_M1_SHIFT: u32 = 2;

/// `CCTRL.M2` bit shift (bits `[7:5]`): Multi-count 2 event select.
pub const CCTRL_M2_SHIFT: u32 = 5;

/// `CCTRL.M3` bit shift (bits `[10:8]`): Multi-count 3 event select.
pub const CCTRL_M3_SHIFT: u32 = 8;

/// 31-bit unsigned counter value mask for `CCNT` and `ICNT` (`bits [30:0]`).
pub const COUNTER_VALUE_MASK: u32 = 0x7FFF_FFFF;

/// Sticky Overflow (`SO`, bit 31) flag mask for `CCNT` and `ICNT`.
pub const COUNTER_OVERFLOW_MASK: u32 = 1 << 31;

/// Decoded reading of a single TriCore 31-bit saturating PMU counter (`CCNT` or `ICNT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterReading {
    /// 31-bit counter value (`raw & 0x7FFF_FFFF`).
    pub value: u32,
    /// `true` if the hardware Sticky Overflow bit (`SO`, bit 31) is set.
    pub overflowed: bool,
}

impl CounterReading {
    /// Decode a raw 32-bit `CCNT` or `ICNT` CSFR value into a [`CounterReading`].
    #[inline(always)]
    pub const fn from_raw(raw: u32) -> Self {
        Self {
            value: raw & COUNTER_VALUE_MASK,
            overflowed: (raw & COUNTER_OVERFLOW_MASK) != 0,
        }
    }

    /// Encode this reading back into a raw 32-bit CSFR register word.
    #[inline(always)]
    pub const fn to_raw(&self) -> u32 {
        let base = self.value & COUNTER_VALUE_MASK;
        if self.overflowed {
            base | COUNTER_OVERFLOW_MASK
        } else {
            base
        }
    }
}

/// Atomic point-in-time snapshot of TriCore cycle (`CCNT`) and instruction (`ICNT`) counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmuSnapshot {
    /// 31-bit CPU clock cycle count (`CCNT[30:0]`).
    pub cycles: u32,
    /// `true` if `CCNT.SO` (bit 31) was set when sampled.
    pub cycles_overflowed: bool,
    /// 31-bit retired instruction count (`ICNT[30:0]`).
    pub instructions: u32,
    /// `true` if `ICNT.SO` (bit 31) was set when sampled.
    pub instructions_overflowed: bool,
}

impl PmuSnapshot {
    /// Construct a snapshot from raw `CCNT` and `ICNT` register values.
    #[inline(always)]
    pub const fn from_raw(raw_ccnt: u32, raw_icnt: u32) -> Self {
        let c = CounterReading::from_raw(raw_ccnt);
        let i = CounterReading::from_raw(raw_icnt);
        Self {
            cycles: c.value,
            cycles_overflowed: c.overflowed,
            instructions: i.value,
            instructions_overflowed: i.overflowed,
        }
    }

    /// Return `true` if either `CCNT` or `ICNT` has its sticky overflow flag set.
    #[inline(always)]
    pub const fn any_overflowed(&self) -> bool {
        self.cycles_overflowed || self.instructions_overflowed
    }

    /// Compute an overflow-checked delta between an earlier `start` snapshot and `self`.
    ///
    /// If either endpoint had its sticky overflow bit set, or if `self` is smaller
    /// than `start` (indicating a reset or wrap), the corresponding delta field is
    /// `None` and the overflow flag is set explicitly instead of silently returning
    /// a wrapped value.
    #[inline(always)]
    pub const fn checked_delta(&self, start: &Self) -> PmuDelta {
        let cycles_overflowed =
            start.cycles_overflowed || self.cycles_overflowed || self.cycles < start.cycles;
        let cycles = if cycles_overflowed {
            None
        } else {
            Some(self.cycles - start.cycles)
        };

        let instructions_overflowed = start.instructions_overflowed
            || self.instructions_overflowed
            || self.instructions < start.instructions;
        let instructions = if instructions_overflowed {
            None
        } else {
            Some(self.instructions - start.instructions)
        };

        PmuDelta {
            cycles,
            instructions,
            cycles_overflowed,
            instructions_overflowed,
        }
    }
}

/// Overflow-aware difference between two [`PmuSnapshot`] readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmuDelta {
    /// Elapsed CPU clock cycles, or `None` if `CCNT` overflowed or regressed.
    pub cycles: Option<u32>,
    /// Elapsed retired instructions, or `None` if `ICNT` overflowed or regressed.
    pub instructions: Option<u32>,
    /// `true` if `CCNT` overflowed or regressed during the measurement window.
    pub cycles_overflowed: bool,
    /// `true` if `ICNT` overflowed or regressed during the measurement window.
    pub instructions_overflowed: bool,
}

impl PmuDelta {
    /// Return `true` if neither cycles nor instructions overflowed.
    #[inline(always)]
    pub const fn is_valid(&self) -> bool {
        !self.cycles_overflowed && !self.instructions_overflowed
    }

    /// Return instructions-per-cycle scaled by `1000` (milli-IPC) using pure
    /// integer arithmetic, or `None` if either counter overflowed or `cycles == 0`.
    #[inline(always)]
    pub const fn ipc_milli(&self) -> Option<u32> {
        match (self.cycles, self.instructions) {
            (Some(c), Some(i)) if c > 0 => Some((((i as u64) * 1000) / (c as u64)) as u32),
            _ => None,
        }
    }
}

/// Low-level register backend abstraction for TriCore PMU CSFR access.
///
/// Production code uses the zero-sized hardware implementation backed by
/// `mfcr`/`mtcr`/`isync`; host unit tests substitute a mock implementation to
/// verify exact register sequencing and overflow handling.
pub trait PmuRegs {
    /// Read `CCTRL` (`0xFC00`).
    fn read_cctrl(&mut self) -> u32;
    /// Write `CCTRL` (`0xFC00`).
    fn write_cctrl(&mut self, val: u32);
    /// Read `CCNT` (`0xFC04`).
    fn read_ccnt(&mut self) -> u32;
    /// Write `CCNT` (`0xFC04`).
    fn write_ccnt(&mut self, val: u32);
    /// Read `ICNT` (`0xFC08`).
    fn read_icnt(&mut self) -> u32;
    /// Write `ICNT` (`0xFC08`).
    fn write_icnt(&mut self, val: u32);
    /// Synchronize the instruction pipeline (`isync`).
    fn isync(&mut self);
    /// Read the current CPU core identifier (`CORE_ID & 0x7`). Defaults to `0`.
    fn read_core_id(&mut self) -> u16 {
        0
    }
}

/// Typed TriCore PMU controller parameterized over a [`PmuRegs`] backend.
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

    /// Enable the performance counters by setting `CCTRL.CE = 1` and issuing `isync`.
    #[inline]
    pub fn start(&mut self) {
        let cctrl = self.regs.read_cctrl();
        self.regs.write_cctrl(cctrl | CCTRL_CE_MASK);
        self.regs.isync();
    }

    /// Stop the performance counters by clearing `CCTRL.CE = 0` and issuing `isync`.
    #[inline]
    pub fn stop(&mut self) {
        let cctrl = self.regs.read_cctrl();
        self.regs.write_cctrl(cctrl & !CCTRL_CE_MASK);
        self.regs.isync();
    }

    /// Return `true` if `CCTRL.CE` (Count Enable) is currently set.
    #[inline]
    pub fn is_running(&mut self) -> bool {
        (self.regs.read_cctrl() & CCTRL_CE_MASK) != 0
    }

    /// Stop counters, clear `CCNT` and `ICNT` (including their sticky overflow
    /// bits), and synchronize the pipeline (`isync`). Counters remain stopped.
    #[inline]
    pub fn reset(&mut self) {
        self.stop();
        self.regs.write_ccnt(0);
        self.regs.write_icnt(0);
        self.regs.isync();
    }

    /// Stop counters, clear `CCNT` and `ICNT` (clearing sticky overflow flags),
    /// and immediately restart counting (`CCTRL.CE = 1`) with `isync`.
    #[inline]
    pub fn reset_and_start(&mut self) {
        self.reset();
        self.start();
    }

    /// Read a synchronized snapshot of `CCNT` and `ICNT` with explicit overflow flags.
    #[inline]
    pub fn snapshot(&mut self) -> PmuSnapshot {
        self.regs.isync();
        let raw_ccnt = self.regs.read_ccnt();
        let raw_icnt = self.regs.read_icnt();
        PmuSnapshot::from_raw(raw_ccnt, raw_icnt)
    }

    /// Read the 31-bit cycle counter (`CCNT`) and its sticky overflow flag.
    #[inline]
    pub fn read_cycles(&mut self) -> CounterReading {
        self.regs.isync();
        CounterReading::from_raw(self.regs.read_ccnt())
    }

    /// Read the 31-bit instruction counter (`ICNT`) and its sticky overflow flag.
    #[inline]
    pub fn read_instructions(&mut self) -> CounterReading {
        self.regs.isync();
        CounterReading::from_raw(self.regs.read_icnt())
    }

    /// Read the current CPU core identifier (`CORE_ID & 0x7`).
    #[inline]
    pub fn core_id(&mut self) -> u16 {
        self.regs.read_core_id()
    }
}

/// [`rustauto_profile::timing::CycleSource`] adapter backed by a [`PmuController`]
/// over any [`PmuRegs`] implementation.
///
/// Reads 31-bit `CCNT` and `ICNT` values without executing privileged `mtcr`
/// counter resets, reports sticky overflow (`CCNT.SO || ICNT.SO`), and forwards
/// the active core identifier (`CORE_ID & 0x7`).
#[cfg(feature = "profile")]
pub struct PmuCycleSource<R: PmuRegs> {
    controller: core::cell::RefCell<PmuController<R>>,
}

#[cfg(feature = "profile")]
impl<R: PmuRegs> PmuCycleSource<R> {
    /// Wrap a [`PmuRegs`] backend as a [`rustauto_profile::timing::CycleSource`].
    #[inline(always)]
    pub const fn new(regs: R) -> Self {
        Self {
            controller: core::cell::RefCell::new(PmuController::new(regs)),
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
        u64::from(self.controller.borrow_mut().read_cycles().value)
    }

    #[inline]
    fn read_instructions(&self) -> u64 {
        u64::from(self.controller.borrow_mut().read_instructions().value)
    }

    #[inline]
    fn overflowed(&self) -> bool {
        self.controller.borrow_mut().snapshot().any_overflowed()
    }

    #[inline]
    fn core_id(&self) -> u16 {
        self.controller.borrow_mut().core_id()
    }
}

/// Zero-sized hardware [`rustauto_profile::timing::CycleSource`] backed by
/// TriCore `CCNT`, `ICNT`, and `CORE_ID` CSFRs.
///
/// Safe to construct in `static` items and pass directly to
/// `SpanRingBuffer::enter_span`. Never executes privileged `mtcr` writes.
#[cfg(all(feature = "profile", not(test)))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PmuClock;

#[cfg(all(feature = "profile", not(test)))]
impl PmuClock {
    /// Create a new TriCore hardware PMU clock adapter.
    #[inline(always)]
    pub const fn new() -> Self {
        Self
    }
}

#[cfg(all(feature = "profile", not(test)))]
impl rustauto_profile::timing::CycleSource for PmuClock {
    #[inline]
    fn read_cycles(&self) -> u64 {
        u64::from(read_cycles().value)
    }

    #[inline]
    fn read_instructions(&self) -> u64 {
        u64::from(read_instructions().value)
    }

    #[inline]
    fn overflowed(&self) -> bool {
        snapshot().any_overflowed()
    }

    #[inline]
    fn core_id(&self) -> u16 {
        PmuController::new(HardwarePmu).core_id()
    }
}

/// Zero-sized hardware PMU backend using TriCore `mfcr`, `mtcr`, and `isync`.
#[cfg(not(test))]
struct HardwarePmu;

#[cfg(not(test))]
impl PmuRegs for HardwarePmu {
    #[inline(always)]
    fn read_cctrl(&mut self) -> u32 {
        // SAFETY: `CCTRL` (`0xFC00`) is a core performance counter CSFR.
        unsafe { mfcr::<{ csfr::CCTRL }>() }
    }

    #[inline(always)]
    fn write_cctrl(&mut self, val: u32) {
        // SAFETY: Updating `CCTRL` only affects performance counter enable/mode bits.
        unsafe { mtcr::<{ csfr::CCTRL }>(val) }
    }

    #[inline(always)]
    fn read_ccnt(&mut self) -> u32 {
        // SAFETY: `CCNT` (`0xFC04`) is a read-only/resettable cycle counter CSFR.
        unsafe { mfcr::<{ csfr::CCNT }>() }
    }

    #[inline(always)]
    fn write_ccnt(&mut self, val: u32) {
        // SAFETY: Writing `CCNT` resets or initializes the cycle counter.
        unsafe { mtcr::<{ csfr::CCNT }>(val) }
    }

    #[inline(always)]
    fn read_icnt(&mut self) -> u32 {
        // SAFETY: `ICNT` (`0xFC08`) is the retired instruction counter CSFR.
        unsafe { mfcr::<{ csfr::ICNT }>() }
    }

    #[inline(always)]
    fn write_icnt(&mut self, val: u32) {
        // SAFETY: Writing `ICNT` resets or initializes the instruction counter.
        unsafe { mtcr::<{ csfr::ICNT }>(val) }
    }

    #[inline(always)]
    fn isync(&mut self) {
        isync();
    }

    #[inline(always)]
    fn read_core_id(&mut self) -> u16 {
        // SAFETY: `CORE_ID` (`0xFE1C`) is a read-only core identification CSFR.
        (unsafe { mfcr::<{ csfr::CORE_ID }>() } & 0x7) as u16
    }
}

/// Start TriCore performance counters (`CCTRL.CE = 1` + `isync`).
///
/// # Safety
/// Executes privileged `mtcr` writes to `CCTRL` (`0xFC00`); caller must have
/// supervisor privilege and ensure no concurrent modification of PMU CSFRs.
#[cfg(not(test))]
#[inline]
pub unsafe fn start() {
    PmuController::new(HardwarePmu).start();
}

/// Stop TriCore performance counters (`CCTRL.CE = 0` + `isync`).
///
/// # Safety
/// Executes privileged `mtcr` writes to `CCTRL` (`0xFC00`); caller must have
/// supervisor privilege and ensure no concurrent modification of PMU CSFRs.
#[cfg(not(test))]
#[inline]
pub unsafe fn stop() {
    PmuController::new(HardwarePmu).stop();
}

/// Return `true` if TriCore performance counters are currently enabled (`CCTRL.CE == 1`).
#[cfg(not(test))]
#[inline]
pub fn is_running() -> bool {
    PmuController::new(HardwarePmu).is_running()
}

/// Stop counters, zero `CCNT` and `ICNT` (clearing sticky overflow flags), and issue `isync`.
///
/// # Safety
/// Executes privileged `mtcr` writes to `CCTRL`/`CCNT`/`ICNT`; caller must have
/// supervisor privilege and coordinate counter resets with active observers.
#[cfg(not(test))]
#[inline]
pub unsafe fn reset() {
    PmuController::new(HardwarePmu).reset();
}

/// Stop counters, zero `CCNT` and `ICNT`, and restart counting (`CCTRL.CE = 1` + `isync`).
///
/// # Safety
/// Executes privileged `mtcr` writes to `CCTRL`/`CCNT`/`ICNT`; caller must have
/// supervisor privilege and coordinate counter resets with active observers.
#[cfg(not(test))]
#[inline]
pub unsafe fn reset_and_start() {
    PmuController::new(HardwarePmu).reset_and_start();
}

/// Capture a synchronized snapshot of `CCNT` and `ICNT` with explicit overflow flags.
#[cfg(not(test))]
#[inline]
pub fn snapshot() -> PmuSnapshot {
    PmuController::new(HardwarePmu).snapshot()
}

/// Read the 31-bit cycle counter (`CCNT`) and its sticky overflow flag.
#[cfg(not(test))]
#[inline]
pub fn read_cycles() -> CounterReading {
    PmuController::new(HardwarePmu).read_cycles()
}

/// Read the 31-bit instruction counter (`ICNT`) and its sticky overflow flag.
#[cfg(not(test))]
#[inline]
pub fn read_instructions() -> CounterReading {
    PmuController::new(HardwarePmu).read_instructions()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RegOp {
        ReadCctrl,
        WriteCctrl(u32),
        ReadCcnt,
        WriteCcnt(u32),
        ReadIcnt,
        WriteIcnt(u32),
        Isync,
    }

    struct MockPmuRegs {
        cctrl: u32,
        ccnt: u32,
        icnt: u32,
        core_id: u16,
        ops: [Option<RegOp>; 32],
        op_len: usize,
    }

    impl MockPmuRegs {
        const fn new(cctrl: u32, ccnt: u32, icnt: u32) -> Self {
            Self {
                cctrl,
                ccnt,
                icnt,
                core_id: 0,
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
        fn read_cctrl(&mut self) -> u32 {
            self.push(RegOp::ReadCctrl);
            self.cctrl
        }
        fn write_cctrl(&mut self, val: u32) {
            self.push(RegOp::WriteCctrl(val));
            self.cctrl = val;
        }
        fn read_ccnt(&mut self) -> u32 {
            self.push(RegOp::ReadCcnt);
            self.ccnt
        }
        fn write_ccnt(&mut self, val: u32) {
            self.push(RegOp::WriteCcnt(val));
            self.ccnt = val;
        }
        fn read_icnt(&mut self) -> u32 {
            self.push(RegOp::ReadIcnt);
            self.icnt
        }
        fn write_icnt(&mut self, val: u32) {
            self.push(RegOp::WriteIcnt(val));
            self.icnt = val;
        }
        fn isync(&mut self) {
            self.push(RegOp::Isync);
        }
        fn read_core_id(&mut self) -> u16 {
            self.core_id & 0x7
        }
    }

    #[test]
    fn start_and_stop_preserve_other_cctrl_bits_and_sync() {
        let initial_cctrl = (0b101 << CCTRL_M1_SHIFT) | (0b011 << CCTRL_M2_SHIFT);
        let mut pmu = PmuController::new(MockPmuRegs::new(initial_cctrl, 0, 0));

        assert!(!pmu.is_running());
        pmu.start();
        assert!(pmu.is_running());
        pmu.stop();
        assert!(!pmu.is_running());

        let log = pmu.regs().log();
        assert_eq!(
            log,
            &[
                Some(RegOp::ReadCctrl),
                Some(RegOp::ReadCctrl),
                Some(RegOp::WriteCctrl(initial_cctrl | CCTRL_CE_MASK)),
                Some(RegOp::Isync),
                Some(RegOp::ReadCctrl),
                Some(RegOp::ReadCctrl),
                Some(RegOp::WriteCctrl(initial_cctrl)),
                Some(RegOp::Isync),
                Some(RegOp::ReadCctrl),
            ]
        );
    }

    #[test]
    fn reset_and_start_stops_zeros_counters_and_restarts_in_order() {
        let mut pmu = PmuController::new(MockPmuRegs::new(
            CCTRL_CE_MASK,
            COUNTER_OVERFLOW_MASK | 0x1234,
            COUNTER_OVERFLOW_MASK | 0x5678,
        ));

        pmu.reset_and_start();

        assert_eq!(pmu.regs().cctrl, CCTRL_CE_MASK);
        assert_eq!(pmu.regs().ccnt, 0);
        assert_eq!(pmu.regs().icnt, 0);
        assert_eq!(
            pmu.regs().log(),
            &[
                Some(RegOp::ReadCctrl),
                Some(RegOp::WriteCctrl(0)),
                Some(RegOp::Isync),
                Some(RegOp::WriteCcnt(0)),
                Some(RegOp::WriteIcnt(0)),
                Some(RegOp::Isync),
                Some(RegOp::ReadCctrl),
                Some(RegOp::WriteCctrl(CCTRL_CE_MASK)),
                Some(RegOp::Isync),
            ]
        );
    }

    #[test]
    fn snapshot_decodes_31bit_values_and_sticky_overflow_flags() {
        let mut pmu = PmuController::new(MockPmuRegs::new(
            CCTRL_CE_MASK,
            COUNTER_OVERFLOW_MASK | 0x7FFF_FFFF,
            0x0000_1234,
        ));

        let snap = pmu.snapshot();
        assert_eq!(snap.cycles, 0x7FFF_FFFF);
        assert!(snap.cycles_overflowed);
        assert_eq!(snap.instructions, 0x1234);
        assert!(!snap.instructions_overflowed);
        assert!(snap.any_overflowed());

        assert_eq!(
            pmu.regs().log(),
            &[
                Some(RegOp::Isync),
                Some(RegOp::ReadCcnt),
                Some(RegOp::ReadIcnt),
            ]
        );
    }

    #[test]
    fn checked_delta_flags_overflow_instead_of_silent_wrap() {
        let start = PmuSnapshot::from_raw(1000, 800);
        let end_ok = PmuSnapshot::from_raw(1500, 1400);
        let delta_ok = end_ok.checked_delta(&start);
        assert!(delta_ok.is_valid());
        assert_eq!(delta_ok.cycles, Some(500));
        assert_eq!(delta_ok.instructions, Some(600));
        assert_eq!(delta_ok.ipc_milli(), Some(1200));

        // Sticky overflow bit set on CCNT must reject cycle delta.
        let end_ovf = PmuSnapshot::from_raw(COUNTER_OVERFLOW_MASK | 2000, 1400);
        let delta_ovf = end_ovf.checked_delta(&start);
        assert!(!delta_ovf.is_valid());
        assert!(delta_ovf.cycles_overflowed);
        assert_eq!(delta_ovf.cycles, None);
        assert!(!delta_ovf.instructions_overflowed);
        assert_eq!(delta_ovf.instructions, Some(600));
        assert_eq!(delta_ovf.ipc_milli(), None);

        // Counter regression without SO bit must also be flagged, never wrapped.
        let end_regressed = PmuSnapshot::from_raw(500, 900);
        let delta_reg = end_regressed.checked_delta(&start);
        assert!(delta_reg.cycles_overflowed);
        assert_eq!(delta_reg.cycles, None);
    }

    #[test]
    fn counter_reading_roundtrip() {
        let raw = COUNTER_OVERFLOW_MASK | 0x1234_5678;
        let r = CounterReading::from_raw(raw);
        assert_eq!(r.value, 0x1234_5678);
        assert!(r.overflowed);
        assert_eq!(r.to_raw(), raw);
    }

    #[cfg(feature = "profile")]
    #[test]
    fn pmu_cycle_source_reports_cycles_instructions_overflow_and_core_id() {
        use rustauto_profile::timing::{
            CycleSource, SPAN_RECORD_SIZE, SpanRecord, SpanRingBuffer, TRACE_HEADER_SIZE, TraceArch,
        };

        let mut regs = MockPmuRegs::new(CCTRL_CE_MASK, 1000, 800);
        regs.core_id = 3;
        let clock = PmuCycleSource::new(regs);

        assert_eq!(clock.read_cycles(), 1000);
        assert_eq!(clock.read_instructions(), 800);
        assert!(!clock.overflowed());
        assert_eq!(clock.core_id(), 3);

        // Verify no privileged write ops occurred during CycleSource reads.
        clock.with_regs_mut(|r| {
            for op in r.log().iter().flatten() {
                assert!(
                    !matches!(
                        op,
                        RegOp::WriteCctrl(_) | RegOp::WriteCcnt(_) | RegOp::WriteIcnt(_)
                    ),
                    "CycleSource must not execute mtcr writes: {op:?}"
                );
            }
            r.op_len = 0;
        });

        // Integrate directly with SpanRingBuffer::enter_span (normal + overflowed span).
        let ring: SpanRingBuffer<4> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
        {
            let _guard = ring.enter_span(0x8000_1000, &clock);
            clock.with_regs_mut(|r| {
                r.ccnt = 1350;
                r.icnt = 1100;
            });
        }
        {
            let _guard = ring.enter_span(0x8000_2000, &clock);
            clock.with_regs_mut(|r| {
                r.ccnt = COUNTER_OVERFLOW_MASK | 0x0000_0040;
                r.icnt = 1200;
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
        assert_eq!(ok_rec.core_id, 3);
        assert!(!ok_rec.overflowed());
        assert_eq!(ok_rec.checked_duration_cycles(), Some(350));
        assert_eq!(ok_rec.instructions, 300);

        let ovf_rec = SpanRecord::from_le_bytes(
            buf[TRACE_HEADER_SIZE + SPAN_RECORD_SIZE..]
                .try_into()
                .unwrap(),
        );
        assert_eq!(ovf_rec.core_id, 3);
        assert!(ovf_rec.overflowed());
        assert_eq!(ovf_rec.checked_duration_cycles(), None);
        assert_eq!(ovf_rec.instructions, 0);
    }
}
