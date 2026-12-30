//! `#![no_std]` zero-allocation execution-time span ring buffer and versioned
//! binary trace serializer for RustAuto TriCore and RH850 targets.
//!
//! Designed for deterministic bounded RAM usage: callers allocate a static
//! [`SpanRingBuffer<N>`], wrap functions with [`SpanRingBuffer::enter_span`]
//! (RAII [`SpanGuard`]), and export captured traces offline via
//! [`SpanRingBuffer::write_buffer`] or [`SpanRingBuffer::stream_chunks`].
//!
//! Interrupts are masked only during brief ring-buffer index/slot updates and
//! are never held across user sink callbacks.

use crate::{ProfileError, StreamError};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

/// 4-byte magic prefix for RustAuto binary timing trace streams (`"RAPR"`).
pub const TRACE_MAGIC: [u8; 4] = *b"RAPR";

/// Binary timing trace format version (`1`).
pub const TRACE_VERSION: u16 = 1;

/// Fixed byte length of the serialized trace stream header (`32` bytes).
pub const TRACE_HEADER_SIZE: usize = 32;

/// Fixed byte length of each serialized [`SpanRecord`] (`40` bytes).
pub const SPAN_RECORD_SIZE: usize = 40;

/// Header flag bit 0: at least one recorded span includes non-zero instruction counts.
pub const HEADER_FLAG_HAS_INSTRUCTIONS: u16 = 1 << 0;

/// Header flag bit 1: at least one recorded span flagged a PMU counter overflow.
pub const HEADER_FLAG_OVERFLOW_SEEN: u16 = 1 << 1;

/// Span flag bit 0: the PMU cycle or instruction counter overflowed during this span.
pub const SPAN_FLAG_OVERFLOW: u16 = 1 << 0;

/// Target architecture identifier recorded in the trace stream header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TraceArch {
    /// Unknown or host target (`0`).
    Unknown = 0,
    /// Infineon AURIX TriCore (`1`).
    TriCore = 1,
    /// Renesas RH850 (`2`).
    Rh850 = 2,
}

impl TraceArch {
    /// Decode a raw `u32` architecture identifier from a trace header.
    #[inline]
    pub const fn from_u32(val: u32) -> Self {
        match val {
            1 => Self::TriCore,
            2 => Self::Rh850,
            _ => Self::Unknown,
        }
    }
}

/// A single completed function timing span stored in [`SpanRingBuffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpanRecord {
    /// ELF32 function address (or caller-defined span identifier).
    pub func_addr: u32,
    /// Optional caller address (`0` if unrecorded).
    pub caller_addr: u32,
    /// Cycle counter timestamp captured at span entry.
    pub start_cycles: u64,
    /// Cycle counter timestamp captured at span exit.
    pub end_cycles: u64,
    /// Retired instruction delta across the span (`0` if unavailable).
    pub instructions: u64,
    /// Core / PE identifier (`0` on single-core systems).
    pub core_id: u16,
    /// Nesting depth at span entry (`0` = root span).
    pub depth: u16,
    /// Span status bitflags (e.g. [`SPAN_FLAG_OVERFLOW`]).
    pub flags: u16,
    /// Reserved alignment field (always `0` in format v1).
    pub reserved: u16,
}

impl SpanRecord {
    /// Zero-initialized placeholder record used to construct const arrays.
    pub const EMPTY: Self = Self {
        func_addr: 0,
        caller_addr: 0,
        start_cycles: 0,
        end_cycles: 0,
        instructions: 0,
        core_id: 0,
        depth: 0,
        flags: 0,
        reserved: 0,
    };

    /// Return `true` if [`SPAN_FLAG_OVERFLOW`] is set on this span.
    #[inline(always)]
    pub const fn overflowed(&self) -> bool {
        (self.flags & SPAN_FLAG_OVERFLOW) != 0
    }

    /// Return saturating elapsed cycles (`end_cycles.saturating_sub(start_cycles)`).
    #[inline(always)]
    pub const fn duration_cycles(&self) -> u64 {
        self.end_cycles.saturating_sub(self.start_cycles)
    }

    /// Serialize this span into a 40-byte little-endian record.
    #[inline]
    pub const fn to_le_bytes(&self) -> [u8; SPAN_RECORD_SIZE] {
        let mut out = [0u8; SPAN_RECORD_SIZE];
        let fa = self.func_addr.to_le_bytes();
        let ca = self.caller_addr.to_le_bytes();
        let sc = self.start_cycles.to_le_bytes();
        let ec = self.end_cycles.to_le_bytes();
        let ins = self.instructions.to_le_bytes();
        let cid = self.core_id.to_le_bytes();
        let dep = self.depth.to_le_bytes();
        let flg = self.flags.to_le_bytes();
        let res = self.reserved.to_le_bytes();

        out[0] = fa[0];
        out[1] = fa[1];
        out[2] = fa[2];
        out[3] = fa[3];
        out[4] = ca[0];
        out[5] = ca[1];
        out[6] = ca[2];
        out[7] = ca[3];
        out[8] = sc[0];
        out[9] = sc[1];
        out[10] = sc[2];
        out[11] = sc[3];
        out[12] = sc[4];
        out[13] = sc[5];
        out[14] = sc[6];
        out[15] = sc[7];
        out[16] = ec[0];
        out[17] = ec[1];
        out[18] = ec[2];
        out[19] = ec[3];
        out[20] = ec[4];
        out[21] = ec[5];
        out[22] = ec[6];
        out[23] = ec[7];
        out[24] = ins[0];
        out[25] = ins[1];
        out[26] = ins[2];
        out[27] = ins[3];
        out[28] = ins[4];
        out[29] = ins[5];
        out[30] = ins[6];
        out[31] = ins[7];
        out[32] = cid[0];
        out[33] = cid[1];
        out[34] = dep[0];
        out[35] = dep[1];
        out[36] = flg[0];
        out[37] = flg[1];
        out[38] = res[0];
        out[39] = res[1];
        out
    }

    /// Deserialize a 40-byte little-endian record into a [`SpanRecord`].
    #[inline]
    pub const fn from_le_bytes(b: [u8; SPAN_RECORD_SIZE]) -> Self {
        Self {
            func_addr: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            caller_addr: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            start_cycles: u64::from_le_bytes([
                b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15],
            ]),
            end_cycles: u64::from_le_bytes([
                b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23],
            ]),
            instructions: u64::from_le_bytes([
                b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31],
            ]),
            core_id: u16::from_le_bytes([b[32], b[33]]),
            depth: u16::from_le_bytes([b[34], b[35]]),
            flags: u16::from_le_bytes([b[36], b[37]]),
            reserved: u16::from_le_bytes([b[38], b[39]]),
        }
    }
}

/// Hardware or mock PMU clock source queried on [`SpanGuard`] entry and exit.
pub trait CycleSource {
    /// Read the current monotonic cycle count.
    fn read_cycles(&self) -> u64;

    /// Read the current retired instruction count (`0` if unsupported).
    #[inline]
    fn read_instructions(&self) -> u64 {
        0
    }

    /// Return `true` if a hardware counter overflow flag is currently set.
    #[inline]
    fn overflowed(&self) -> bool {
        false
    }

    /// Return the current CPU / PE core identifier (`0` by default).
    #[inline]
    fn core_id(&self) -> u16 {
        0
    }
}

/// Architecture-aware brief interrupt mask token.
#[inline(always)]
fn irq_disable_and_save() -> u32 {
    #[cfg(target_arch = "tricore")]
    {
        let prev: u32;
        // SAFETY: Brief interrupt masking for ring-buffer index update on TriCore.
        unsafe {
            core::arch::asm!(
                "disable {dst}",
                dst = out(reg_data) prev,
                options(nostack, preserves_flags),
            );
        }
        prev
    }
    #[cfg(target_arch = "rh850")]
    {
        let prev: u32;
        // SAFETY: Brief EI-level interrupt masking for ring-buffer index update on RH850.
        unsafe {
            core::arch::asm!(
                "stsr 5, {dst}, 0",
                "di",
                dst = out(reg) prev,
                options(nostack, preserves_flags),
            );
        }
        prev
    }
    #[cfg(not(any(target_arch = "tricore", target_arch = "rh850")))]
    {
        0
    }
}

#[inline(always)]
fn irq_restore(_prev: u32) {
    #[cfg(target_arch = "tricore")]
    {
        // SAFETY: Restores the `ICR.IE` state saved by `irq_disable_and_save`.
        unsafe {
            core::arch::asm!(
                "restore {src}",
                src = in(reg_data) _prev,
                options(nostack, preserves_flags),
            );
        }
    }
    #[cfg(target_arch = "rh850")]
    {
        core::sync::atomic::compiler_fence(Ordering::Release);
        if (_prev & (1 << 5)) == 0 {
            // SAFETY: Re-enables EI interrupts when previously enabled.
            unsafe {
                core::arch::asm!("ei", options(nostack, preserves_flags));
            }
        }
    }
}

struct RingState<const N: usize> {
    slots: [SpanRecord; N],
    head: usize,
    len: usize,
    dropped: u32,
    has_instructions: bool,
    overflow_seen: bool,
}

impl<const N: usize> RingState<N> {
    const fn new() -> Self {
        Self {
            slots: [SpanRecord::EMPTY; N],
            head: 0,
            len: 0,
            dropped: 0,
            has_instructions: false,
            overflow_seen: false,
        }
    }
}

/// Fixed-capacity, statically allocatable `#![no_std]` ring buffer for timing spans.
///
/// Uses zero heap allocation and deterministic bounded RAM (`N * 40` bytes plus
/// small metadata). When full, newly completed spans are dropped and counted in
/// [`SpanRingBuffer::dropped_count`].
pub struct SpanRingBuffer<const N: usize> {
    arch: TraceArch,
    cpu_hz: u32,
    lock: AtomicBool,
    active_depth: [AtomicU16; 8],
    state: UnsafeCell<RingState<N>>,
}

// SAFETY: All interior mutable access to `state` is serialized through the
// IRQ-masked spinlock `self.lock`.
unsafe impl<const N: usize> Sync for SpanRingBuffer<N> {}

impl<const N: usize> SpanRingBuffer<N> {
    /// Create a new empty ring buffer for `arch` and optional `cpu_hz` (`0` if unknown).
    pub const fn new(arch: TraceArch, cpu_hz: u32) -> Self {
        Self {
            arch,
            cpu_hz,
            lock: AtomicBool::new(false),
            active_depth: [const { AtomicU16::new(0) }; 8],
            state: UnsafeCell::new(RingState::new()),
        }
    }

    #[inline(always)]
    fn depth_slot(&self, core_id: u16) -> &AtomicU16 {
        match self.active_depth.get(usize::from(core_id)) {
            Some(slot) => slot,
            None => &self.active_depth[0],
        }
    }

    /// Execute `f` with local interrupts masked and `self.lock` held.
    #[inline]
    fn with_lock<R>(&self, f: impl FnOnce(&mut RingState<N>) -> R) -> R {
        let saved_irq = irq_disable_and_save();
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        // SAFETY: Mutual exclusion is guaranteed by `self.lock` + IRQ masking.
        let result = f(unsafe { &mut *self.state.get() });
        self.lock.store(false, Ordering::Release);
        irq_restore(saved_irq);
        result
    }

    /// Return the fixed slot capacity `N`.
    #[inline(always)]
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Return the target architecture recorded in serialized headers.
    #[inline(always)]
    pub const fn arch(&self) -> TraceArch {
        self.arch
    }

    /// Return the configured CPU clock frequency in Hz (`0` if unspecified).
    #[inline(always)]
    pub const fn cpu_hz(&self) -> u32 {
        self.cpu_hz
    }

    /// Return the number of completed spans currently stored in the ring buffer.
    #[inline]
    pub fn len(&self) -> usize {
        self.with_lock(|s| s.len)
    }

    /// Return `true` if no spans are currently stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return the cumulative number of spans dropped because the buffer was full.
    #[inline]
    pub fn dropped_count(&self) -> u32 {
        self.with_lock(|s| s.dropped)
    }

    /// Return `true` if the internal spinlock is currently held (useful for testing
    /// that user sink callbacks are never invoked under lock).
    #[inline]
    pub fn is_locked(&self) -> bool {
        self.lock.load(Ordering::Relaxed)
    }

    /// Clear all stored spans, reset the dropped counter, and clear overflow/IPC flags.
    pub fn reset(&self) {
        self.with_lock(|s| {
            s.head = 0;
            s.len = 0;
            s.dropped = 0;
            s.has_instructions = false;
            s.overflow_seen = false;
        });
    }

    /// Record a completed [`SpanRecord`] into the ring buffer.
    ///
    /// Returns `true` if stored, or `false` if the ring buffer is full (in which
    /// case [`dropped_count`](Self::dropped_count) is incremented saturatingly).
    pub fn record_span(&self, span: SpanRecord) -> bool {
        self.with_lock(|s| {
            if N == 0 || s.len >= N {
                s.dropped = s.dropped.saturating_add(1);
                return false;
            }
            let write_idx = (s.head + s.len) % N;
            s.slots[write_idx] = span;
            s.len += 1;
            if span.instructions != 0 {
                s.has_instructions = true;
            }
            if span.overflowed() {
                s.overflow_seen = true;
            }
            true
        })
    }

    /// Enter a scoped timing span for `func_addr` using `clock`.
    ///
    /// Dropping the returned [`SpanGuard`] automatically captures the end
    /// counters, decrements the nesting depth, and records the span.
    #[inline]
    pub fn enter_span<'a, C: CycleSource>(
        &'a self,
        func_addr: u32,
        clock: &'a C,
    ) -> SpanGuard<'a, N, C> {
        self.enter_span_with_caller(func_addr, 0, clock)
    }

    /// Enter a scoped timing span for `func_addr` with an explicit `caller_addr`.
    #[inline]
    pub fn enter_span_with_caller<'a, C: CycleSource>(
        &'a self,
        func_addr: u32,
        caller_addr: u32,
        clock: &'a C,
    ) -> SpanGuard<'a, N, C> {
        let core_id = clock.core_id();
        let depth = self.depth_slot(core_id).fetch_add(1, Ordering::Relaxed);
        let start_cycles = clock.read_cycles();
        let start_instructions = clock.read_instructions();
        let start_overflow = clock.overflowed();
        SpanGuard {
            buffer: self,
            clock,
            func_addr,
            caller_addr,
            start_cycles,
            start_instructions,
            start_overflow,
            core_id,
            depth,
        }
    }

    /// Return the exact serialized byte size for the spans currently stored.
    #[inline]
    pub fn buffer_size(&self) -> usize {
        let count = self.len();
        TRACE_HEADER_SIZE + count * SPAN_RECORD_SIZE
    }

    fn encode_header(
        &self,
        count: usize,
        dropped: u32,
        has_instructions: bool,
        overflow_seen: bool,
    ) -> [u8; TRACE_HEADER_SIZE] {
        let mut hdr = [0u8; TRACE_HEADER_SIZE];
        let mut flags = 0u16;
        if has_instructions {
            flags |= HEADER_FLAG_HAS_INSTRUCTIONS;
        }
        if overflow_seen {
            flags |= HEADER_FLAG_OVERFLOW_SEEN;
        }

        hdr[0..4].copy_from_slice(&TRACE_MAGIC);
        hdr[4..6].copy_from_slice(&TRACE_VERSION.to_le_bytes());
        hdr[6..8].copy_from_slice(&flags.to_le_bytes());
        hdr[8..12].copy_from_slice(&(self.arch as u32).to_le_bytes());
        hdr[12..16].copy_from_slice(&self.cpu_hz.to_le_bytes());
        hdr[16..20].copy_from_slice(&(count as u32).to_le_bytes());
        hdr[20..24].copy_from_slice(&dropped.to_le_bytes());
        hdr[24..28].copy_from_slice(&(SPAN_RECORD_SIZE as u32).to_le_bytes());
        hdr[28..32].copy_from_slice(&0u32.to_le_bytes());
        hdr
    }

    /// Serialize the complete versioned `RAPR` v1 timing trace into `buf`.
    ///
    /// If `buf.len()` is smaller than required, returns
    /// `Err(ProfileError::BufferTooSmall)` without modifying `buf`.
    pub fn write_buffer(&self, buf: &mut [u8]) -> Result<usize, ProfileError> {
        self.with_lock(|s| {
            let required = TRACE_HEADER_SIZE + s.len * SPAN_RECORD_SIZE;
            if buf.len() < required {
                return Err(ProfileError::BufferTooSmall {
                    required,
                    available: buf.len(),
                });
            }
            let hdr = self.encode_header(s.len, s.dropped, s.has_instructions, s.overflow_seen);
            buf[..TRACE_HEADER_SIZE].copy_from_slice(&hdr);

            let mut offset = TRACE_HEADER_SIZE;
            for i in 0..s.len {
                let idx = (s.head + i) % N;
                let rec = s.slots[idx].to_le_bytes();
                buf[offset..offset + SPAN_RECORD_SIZE].copy_from_slice(&rec);
                offset += SPAN_RECORD_SIZE;
            }
            Ok(required)
        })
    }

    /// Stream the versioned `RAPR` v1 timing trace in chunks of at most
    /// `scratch.len()` bytes into `sink`, using zero heap allocation.
    ///
    /// Snapshots header metadata and all stored records under a single brief lock
    /// so concurrent writers cannot tear records mid-stream, then releases the lock
    /// and IRQ mask before invoking `sink`.
    pub fn stream_chunks<F, E>(
        &self,
        scratch: &mut [u8],
        mut sink: F,
    ) -> Result<usize, StreamError<E>>
    where
        F: FnMut(&[u8]) -> Result<(), E>,
    {
        if scratch.is_empty() {
            return Err(StreamError::InvalidScratchBuffer);
        }

        // Snapshot header and records atomically under a single lock so concurrent
        // writers cannot tear or reorder entries while streaming to `sink`.
        let (head, count, hdr, snapshot) = self.with_lock(|s| {
            let hdr = self.encode_header(s.len, s.dropped, s.has_instructions, s.overflow_seen);
            (s.head, s.len, hdr, s.slots)
        });

        let mut total_written = 0usize;
        let mut scratch_used = 0usize;

        let mut push_bytes = |src: &[u8],
                              scratch: &mut [u8],
                              scratch_used: &mut usize,
                              total_written: &mut usize|
         -> Result<(), StreamError<E>> {
            let mut pos = 0usize;
            while pos < src.len() {
                let space = scratch.len() - *scratch_used;
                let take = (src.len() - pos).min(space);
                scratch[*scratch_used..*scratch_used + take].copy_from_slice(&src[pos..pos + take]);
                *scratch_used += take;
                pos += take;
                if *scratch_used == scratch.len() {
                    sink(&scratch[..*scratch_used]).map_err(StreamError::Sink)?;
                    *total_written += *scratch_used;
                    *scratch_used = 0;
                }
            }
            Ok(())
        };

        push_bytes(&hdr, scratch, &mut scratch_used, &mut total_written)?;

        for i in 0..count {
            let idx = (head + i) % N;
            let rec_bytes = snapshot[idx].to_le_bytes();
            push_bytes(&rec_bytes, scratch, &mut scratch_used, &mut total_written)?;
        }

        if scratch_used > 0 {
            sink(&scratch[..scratch_used]).map_err(StreamError::Sink)?;
            total_written += scratch_used;
        }

        Ok(total_written)
    }
}

/// RAII scoped span guard returned by [`SpanRingBuffer::enter_span`].
///
/// Captures start counters on creation and records the completed [`SpanRecord`]
/// into the ring buffer when dropped.
#[must_use = "dropping the SpanGuard immediately finishes and records the span"]
pub struct SpanGuard<'a, const N: usize, C: CycleSource> {
    buffer: &'a SpanRingBuffer<N>,
    clock: &'a C,
    func_addr: u32,
    caller_addr: u32,
    start_cycles: u64,
    start_instructions: u64,
    start_overflow: bool,
    core_id: u16,
    depth: u16,
}

impl<const N: usize, C: CycleSource> Drop for SpanGuard<'_, N, C> {
    #[inline]
    fn drop(&mut self) {
        let end_cycles = self.clock.read_cycles();
        let end_instructions = self.clock.read_instructions();
        let end_overflow = self.clock.overflowed();
        let core_id = self.core_id;

        self.buffer
            .depth_slot(core_id)
            .fetch_sub(1, Ordering::Relaxed);

        let overflowed = self.start_overflow
            || end_overflow
            || end_cycles < self.start_cycles
            || end_instructions < self.start_instructions;
        let instructions = if overflowed {
            0
        } else {
            end_instructions - self.start_instructions
        };

        let record = SpanRecord {
            func_addr: self.func_addr,
            caller_addr: self.caller_addr,
            start_cycles: self.start_cycles,
            end_cycles,
            instructions,
            core_id,
            depth: self.depth,
            flags: if overflowed { SPAN_FLAG_OVERFLOW } else { 0 },
            reserved: 0,
        };
        let _ = self.buffer.record_span(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicBool as TestAtomicBool, AtomicU64};
    use std::vec;
    use std::vec::Vec;

    struct MockClock {
        cycles: AtomicU64,
        insns: AtomicU64,
        ovf: TestAtomicBool,
        core: u16,
    }

    impl MockClock {
        const fn new(core: u16) -> Self {
            Self {
                cycles: AtomicU64::new(0),
                insns: AtomicU64::new(0),
                ovf: TestAtomicBool::new(false),
                core,
            }
        }

        fn advance(&self, dc: u64, di: u64) {
            self.cycles.fetch_add(dc, Ordering::Relaxed);
            self.insns.fetch_add(di, Ordering::Relaxed);
        }

        fn set_overflow(&self, ovf: bool) {
            self.ovf.store(ovf, Ordering::Relaxed);
        }
    }

    impl CycleSource for MockClock {
        fn read_cycles(&self) -> u64 {
            self.cycles.load(Ordering::Relaxed)
        }
        fn read_instructions(&self) -> u64 {
            self.insns.load(Ordering::Relaxed)
        }
        fn overflowed(&self) -> bool {
            self.ovf.load(Ordering::Relaxed)
        }
        fn core_id(&self) -> u16 {
            self.core
        }
    }

    #[test]
    fn nested_spans_record_depth_cycles_and_instructions() {
        static RING: SpanRingBuffer<8> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
        RING.reset();
        let clock = MockClock::new(0);

        clock.advance(100, 80);
        {
            let _outer = RING.enter_span(0x8000_1000, &clock);
            clock.advance(50, 40);
            {
                let _inner = RING.enter_span_with_caller(0x8000_2000, 0x8000_1000, &clock);
                clock.advance(200, 180);
            }
            clock.advance(30, 20);
        }

        assert_eq!(RING.len(), 2);
        assert_eq!(RING.dropped_count(), 0);

        let required = RING.buffer_size();
        assert_eq!(required, TRACE_HEADER_SIZE + 2 * SPAN_RECORD_SIZE);
        let mut buf = vec![0u8; required];
        let written = RING.write_buffer(&mut buf).unwrap();
        assert_eq!(written, required);

        assert_eq!(&buf[0..4], &TRACE_MAGIC);
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), TRACE_VERSION);
        assert_eq!(
            u16::from_le_bytes([buf[6], buf[7]]),
            HEADER_FLAG_HAS_INSTRUCTIONS
        );
        assert_eq!(u32::from_le_bytes(buf[8..12].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_le_bytes(buf[12..16].try_into().unwrap()),
            300_000_000
        );
        assert_eq!(u32::from_le_bytes(buf[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(buf[20..24].try_into().unwrap()), 0);

        let inner = SpanRecord::from_le_bytes(buf[32..72].try_into().unwrap());
        let outer = SpanRecord::from_le_bytes(buf[72..112].try_into().unwrap());

        assert_eq!(inner.func_addr, 0x8000_2000);
        assert_eq!(inner.caller_addr, 0x8000_1000);
        assert_eq!(inner.depth, 1);
        assert_eq!(inner.start_cycles, 150);
        assert_eq!(inner.end_cycles, 350);
        assert_eq!(inner.instructions, 180);

        assert_eq!(outer.func_addr, 0x8000_1000);
        assert_eq!(outer.depth, 0);
        assert_eq!(outer.start_cycles, 100);
        assert_eq!(outer.end_cycles, 380);
        assert_eq!(outer.instructions, 240);
    }

    #[test]
    fn full_ring_tracks_dropped_spans_and_overflow_flag() {
        let ring: SpanRingBuffer<2> = SpanRingBuffer::new(TraceArch::Rh850, 400_000_000);
        let clock = MockClock::new(1);

        {
            let _g1 = ring.enter_span(0x1000, &clock);
            clock.advance(10, 5);
        }
        {
            let _g2 = ring.enter_span(0x2000, &clock);
            clock.advance(20, 10);
            clock.set_overflow(true);
        }
        {
            let _g3 = ring.enter_span(0x3000, &clock);
            clock.advance(30, 15);
        }

        assert_eq!(ring.len(), 2);
        assert_eq!(ring.dropped_count(), 1);

        let mut buf = vec![0u8; ring.buffer_size()];
        ring.write_buffer(&mut buf).unwrap();
        let hdr_flags = u16::from_le_bytes([buf[6], buf[7]]);
        assert_ne!(hdr_flags & HEADER_FLAG_OVERFLOW_SEEN, 0);
        assert_eq!(u32::from_le_bytes(buf[20..24].try_into().unwrap()), 1);

        let rec2 = SpanRecord::from_le_bytes(buf[72..112].try_into().unwrap());
        assert!(rec2.overflowed());
        assert_eq!(rec2.core_id, 1);
    }

    #[test]
    fn stream_chunks_matches_write_buffer_and_never_holds_lock_in_sink() {
        let ring: SpanRingBuffer<16> = SpanRingBuffer::new(TraceArch::TriCore, 200_000_000);
        let clock = MockClock::new(0);

        for i in 0..5u32 {
            let _g = ring.enter_span(0x8000_0000 + i * 0x100, &clock);
            clock.advance(100 + u64::from(i) * 50, 90 + u64::from(i) * 40);
        }

        let required = ring.buffer_size();
        let mut expected = vec![0u8; required];
        assert_eq!(ring.write_buffer(&mut expected).unwrap(), required);

        // Undersized write_buffer must fail without mutating buffer.
        let mut small = vec![0xAAu8; required - 1];
        assert_eq!(
            ring.write_buffer(&mut small),
            Err(ProfileError::BufferTooSmall {
                required,
                available: required - 1,
            })
        );
        assert!(small.iter().all(|&b| b == 0xAA));

        // Empty scratch must return InvalidScratchBuffer.
        let mut empty = [];
        assert_eq!(
            ring.stream_chunks(&mut empty, |_| -> Result<(), ()> { Ok(()) }),
            Err(StreamError::InvalidScratchBuffer)
        );

        // Stream with various scratch sizes and verify lock is unlocked inside sink.
        for chunk_size in [1usize, 7, 16, 32, 40, 64, 128, required, required + 16] {
            let mut scratch = vec![0u8; chunk_size];
            let mut out = Vec::with_capacity(required);
            let n = ring
                .stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
                    assert!(
                        !ring.is_locked(),
                        "ring lock must not be held during sink callback"
                    );
                    assert!(!chunk.is_empty() && chunk.len() <= chunk_size);
                    out.extend_from_slice(chunk);
                    Ok(())
                })
                .unwrap();
            assert_eq!(n, required);
            assert_eq!(out, expected, "mismatch for chunk_size={chunk_size}");
        }

        // Propagate sink error.
        let mut scratch = [0u8; 32];
        let mut calls = 0usize;
        let err = ring
            .stream_chunks(&mut scratch, |_| -> Result<(), &'static str> {
                calls += 1;
                if calls == 2 { Err("rtt full") } else { Ok(()) }
            })
            .unwrap_err();
        assert_eq!(err, StreamError::Sink("rtt full"));
        assert_eq!(calls, 2);
    }

    #[test]
    fn per_core_active_depth_and_snapshot_isolation() {
        let ring: SpanRingBuffer<8> = SpanRingBuffer::new(TraceArch::Rh850, 400_000_000);
        let c0 = MockClock::new(0);
        let c1 = MockClock::new(1);

        {
            let _g0_outer = ring.enter_span(0x1000, &c0);
            let _g1_outer = ring.enter_span(0x2000, &c1);
            c0.advance(10, 5);
            c1.advance(20, 10);
            {
                let _g1_inner = ring.enter_span(0x2100, &c1);
                c1.advance(5, 2);
            }
        }

        let mut expected = vec![0u8; ring.buffer_size()];
        ring.write_buffer(&mut expected).unwrap();
        let r_g1_inner = SpanRecord::from_le_bytes(expected[32..72].try_into().unwrap());
        let r_g1_outer = SpanRecord::from_le_bytes(expected[72..112].try_into().unwrap());
        let r_g0_outer = SpanRecord::from_le_bytes(expected[112..152].try_into().unwrap());
        assert_eq!((r_g1_inner.core_id, r_g1_inner.depth), (1, 1));
        assert_eq!((r_g1_outer.core_id, r_g1_outer.depth), (1, 0));
        assert_eq!((r_g0_outer.core_id, r_g0_outer.depth), (0, 0));

        // Mutating the ring inside the sink callback must not tear the streamed snapshot.
        let mut scratch = [0u8; 17];
        let mut streamed = Vec::with_capacity(expected.len());
        let mut mutated = false;
        ring.stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
            assert!(!ring.is_locked());
            if !mutated {
                mutated = true;
                ring.reset();
                let _ = ring.record_span(SpanRecord {
                    func_addr: 0xDEAD_BEEF,
                    ..SpanRecord::EMPTY
                });
            }
            streamed.extend_from_slice(chunk);
            Ok(())
        })
        .unwrap();
        assert_eq!(streamed, expected);
    }
}
