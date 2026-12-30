#![no_std]

//! Safe `#![no_std]` Rust API for the RustAuto bare-metal LLVM Raw Profile v10
//! runtime (`runtime/c/src/profile_baremetal.c` / `libclang_rt.profile.a`).
//!
//! Designed for ISO 26262-6 ASIL D MC/DC coverage collection on TriCore and
//! RH850 targets with zero heap allocation, bounds-checked buffer serialization,
//! chunked streaming for RAM-constrained MCUs, and IRQ+SMP synchronized counter
//! resets and snapshots.

#[cfg(test)]
extern crate std;

pub mod timing;

use core::ffi::c_void;
use core::fmt;
use core::slice;

const PROF_OK: i32 = 0;
const PROF_ERR_TOO_SMALL: i32 = -2;
const PROF_ERR_INVALID: i32 = -3;
const PROF_ERR_SINK: i32 = -4;

type RawSinkFn = unsafe extern "C" fn(chunk: *const u8, len: usize, ctx: *mut c_void) -> i32;

unsafe extern "C" {
    fn __llvm_profile_get_magic() -> u64;
    fn __llvm_profile_get_version() -> u64;
    fn __llvm_profile_get_size_for_buffer() -> u64;
    fn rustauto_profile_reset_counters();
    fn rustauto_profile_write_buffer(buf: *mut u8, buf_len: usize, written_out: *mut usize) -> i32;
    fn rustauto_profile_stream(
        scratch: *mut u8,
        scratch_len: usize,
        sink: RawSinkFn,
        ctx: *mut c_void,
        total_written_out: *mut usize,
    ) -> i32;
}

/// Errors returned by [`write_buffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileError {
    /// Destination slice is smaller than [`buffer_size()`]. Zero bytes were written.
    BufferTooSmall { required: usize, available: usize },
    /// Underlying runtime returned an unexpected non-zero status code.
    RuntimeError(i32),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall {
                required,
                available,
            } => write!(
                f,
                "profile buffer too small: required {required} bytes, available {available} bytes"
            ),
            Self::RuntimeError(code) => write!(f, "profile runtime error (code {code})"),
        }
    }
}

/// Errors returned by [`stream_chunks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamError<E> {
    /// Caller provided a zero-length scratch buffer.
    InvalidScratchBuffer,
    /// User sink callback returned an error.
    Sink(E),
    /// Underlying runtime returned an unexpected non-zero status code.
    RuntimeError(i32),
}

impl<E: fmt::Display> fmt::Display for StreamError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidScratchBuffer => write!(f, "streaming scratch buffer must be non-empty"),
            Self::Sink(err) => write!(f, "profile stream sink failed: {err}"),
            Self::RuntimeError(code) => write!(f, "profile stream runtime error (code {code})"),
        }
    }
}

/// Returns the LLVM Raw Profile v10 32-bit magic word.
#[inline]
pub fn magic() -> u64 {
    // SAFETY: Pure read-only runtime constant query.
    unsafe { __llvm_profile_get_magic() }
}

/// Returns the LLVM Raw Profile format version (`10`).
#[inline]
pub fn version() -> u64 {
    // SAFETY: Pure read-only runtime constant query.
    unsafe { __llvm_profile_get_version() }
}

/// Returns the exact number of bytes required to serialize the current
/// LLVM Raw Profile v10 payload.
#[inline]
pub fn buffer_size() -> usize {
    // SAFETY: Pure read-only computation over linker section boundary symbols.
    unsafe { __llvm_profile_get_size_for_buffer() as usize }
}

/// Resets all coverage execution counters and MC/DC condition bitmaps to zero
/// under interrupt-masked SMP synchronization.
#[inline]
pub fn reset_counters() {
    // SAFETY: Synchronized reset of `__llvm_prf_cnts` and `__llvm_prf_bits`.
    unsafe { rustauto_profile_reset_counters() }
}

/// Serializes the complete LLVM Raw Profile v10 payload into `buf`.
///
/// If `buf.len() < buffer_size()`, returns `Err(ProfileError::BufferTooSmall)`
/// and guarantees that zero bytes are written to `buf`.
pub fn write_buffer(buf: &mut [u8]) -> Result<usize, ProfileError> {
    let required = buffer_size();
    if buf.len() < required {
        return Err(ProfileError::BufferTooSmall {
            required,
            available: buf.len(),
        });
    }

    let mut written: usize = 0;
    // SAFETY: `buf` is valid for writes of `buf.len()` bytes and `written` is a valid out pointer.
    let rc = unsafe { rustauto_profile_write_buffer(buf.as_mut_ptr(), buf.len(), &mut written) };
    match rc {
        PROF_OK => Ok(written),
        PROF_ERR_TOO_SMALL => Err(ProfileError::BufferTooSmall {
            required: buffer_size(),
            available: buf.len(),
        }),
        other => Err(ProfileError::RuntimeError(other)),
    }
}

struct StreamCtx<'a, F, E> {
    sink: &'a mut F,
    err: Option<E>,
}

unsafe extern "C" fn stream_trampoline<F, E>(chunk: *const u8, len: usize, ctx: *mut c_void) -> i32
where
    F: FnMut(&[u8]) -> Result<(), E>,
{
    // SAFETY: `ctx` points to a live `StreamCtx<F, E>` on the caller's stack for the duration
    // of `rustauto_profile_stream`, and `chunk..chunk+len` is a valid initialized scratch slice.
    let state = unsafe { &mut *(ctx as *mut StreamCtx<'_, F, E>) };
    let bytes = unsafe { slice::from_raw_parts(chunk, len) };
    match (state.sink)(bytes) {
        Ok(()) => 0,
        Err(e) => {
            state.err = Some(e);
            -1
        }
    }
}

/// Streams the LLVM Raw Profile v10 payload in chunks of at most `scratch.len()`
/// bytes into `sink`, using zero heap allocation.
///
/// The concatenated chunks are guaranteed to be byte-for-byte identical to
/// [`write_buffer`]. The runtime releases its internal lock and restores local
/// interrupts before invoking `sink`, avoiding recursive lock deadlocks.
pub fn stream_chunks<F, E>(scratch: &mut [u8], mut sink: F) -> Result<usize, StreamError<E>>
where
    F: FnMut(&[u8]) -> Result<(), E>,
{
    if scratch.is_empty() {
        return Err(StreamError::InvalidScratchBuffer);
    }

    let mut ctx = StreamCtx {
        sink: &mut sink,
        err: None,
    };
    let mut total_written: usize = 0;

    // SAFETY: `scratch` is valid for `scratch.len()` bytes, `ctx` outlives the call, and
    // `stream_trampoline` matches `RawSinkFn`.
    let rc = unsafe {
        rustauto_profile_stream(
            scratch.as_mut_ptr(),
            scratch.len(),
            stream_trampoline::<F, E>,
            (&mut ctx as *mut StreamCtx<'_, F, E>).cast::<c_void>(),
            &mut total_written,
        )
    };

    match rc {
        PROF_OK => Ok(total_written),
        PROF_ERR_INVALID => Err(StreamError::InvalidScratchBuffer),
        PROF_ERR_SINK => match ctx.err {
            Some(e) => Err(StreamError::Sink(e)),
            None => Err(StreamError::RuntimeError(PROF_ERR_SINK)),
        },
        other => Err(StreamError::RuntimeError(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier, Mutex};
    use std::thread;
    use std::vec;
    use std::vec::Vec;

    // Serialize tests that mutate the process-global synthetic profile sections.
    static TEST_MUTEX: Mutex<()> = Mutex::new(());

    unsafe extern "C" {
        fn rustauto_test_set_counter(idx: usize, val: u64);
        fn rustauto_test_get_counter(idx: usize) -> u64;
        fn rustauto_test_set_bitmap(idx: usize, val: u8);
        fn rustauto_test_get_bitmap(idx: usize) -> u8;
        fn rustauto_test_reset_lock_stats();
        fn rustauto_test_get_lock_count() -> u64;
        fn rustauto_test_get_locked_copy_bytes() -> u64;
        fn rustauto_test_get_unlocked_copy_bytes() -> u64;
        fn rustauto_test_is_prof_locked() -> u32;
    }

    #[test]
    fn undersized_slice_returns_error_and_writes_zero_bytes() {
        let _guard = TEST_MUTEX.lock().unwrap();
        let required = buffer_size();
        assert!(required > 128, "expected header + sections, got {required}");

        const CANARY: u8 = 0xA5;
        let mut backing = vec![CANARY; required + 32];
        let small_len = required - 1;

        let err = write_buffer(&mut backing[..small_len]).unwrap_err();
        assert_eq!(
            err,
            ProfileError::BufferTooSmall {
                required,
                available: small_len,
            }
        );
        assert!(
            backing.iter().all(|&b| b == CANARY),
            "undersized write_buffer must not modify any bytes"
        );
    }

    #[test]
    fn write_buffer_respects_exact_boundary_and_magic_version() {
        let _guard = TEST_MUTEX.lock().unwrap();
        unsafe {
            rustauto_test_set_counter(0, 11);
            rustauto_test_set_counter(1, 22);
            rustauto_test_set_bitmap(0, 0x0f);
        }

        let required = buffer_size();
        const CANARY: u8 = 0x5A;
        let mut backing = vec![CANARY; required + 16];
        let written = write_buffer(&mut backing[..required]).unwrap();
        assert_eq!(written, required);
        assert!(
            backing[required..].iter().all(|&b| b == CANARY),
            "write_buffer must not write past the exact slice boundary"
        );

        let hdr_magic = u64::from_le_bytes(backing[0..8].try_into().unwrap());
        let hdr_ver = u64::from_le_bytes(backing[8..16].try_into().unwrap());
        assert_eq!(hdr_magic, magic());
        assert_eq!(hdr_ver, version());
        assert_eq!(hdr_ver, 10);
    }

    #[test]
    fn streaming_matches_single_buffer_byte_for_byte() {
        let _guard = TEST_MUTEX.lock().unwrap();
        unsafe {
            rustauto_test_set_counter(0, 100);
            rustauto_test_set_counter(1, 200);
            rustauto_test_set_counter(2, 300);
            rustauto_test_set_counter(3, 400);
            rustauto_test_set_bitmap(0, 0x11);
            rustauto_test_set_bitmap(4, 0xee);
        }

        let required = buffer_size();
        let mut full = vec![0u8; required];
        let written = write_buffer(&mut full).unwrap();
        assert_eq!(written, required);

        for chunk_size in [1usize, 7, 16, 17, 64, 128, required, required + 32] {
            let mut scratch = vec![0u8; chunk_size];
            let mut reassembled = Vec::with_capacity(required);
            let mut calls = 0usize;
            let streamed = stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
                assert!(!chunk.is_empty() && chunk.len() <= chunk_size);
                reassembled.extend_from_slice(chunk);
                calls += 1;
                Ok(())
            })
            .unwrap();

            assert_eq!(streamed, required);
            assert!(calls >= 1);
            assert_eq!(
                reassembled, full,
                "streamed output diverged from write_buffer for chunk_size={chunk_size}"
            );
        }
    }

    #[test]
    fn streaming_rejects_empty_scratch_and_propagates_sink_error() {
        let _guard = TEST_MUTEX.lock().unwrap();
        let mut empty = [];
        let err =
            stream_chunks(&mut empty, |_| -> Result<(), &'static str> { Ok(()) }).unwrap_err();
        assert_eq!(err, StreamError::InvalidScratchBuffer);

        let mut scratch = [0u8; 32];
        let mut chunks_seen = 0usize;
        let err = stream_chunks(&mut scratch, |_| -> Result<(), &'static str> {
            chunks_seen += 1;
            if chunks_seen == 2 {
                Err("transport full")
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(err, StreamError::Sink("transport full"));
        assert_eq!(chunks_seen, 2);
    }

    #[test]
    fn reset_counters_zeros_counters_and_bitmaps() {
        let _guard = TEST_MUTEX.lock().unwrap();
        unsafe {
            rustauto_test_set_counter(0, 42);
            rustauto_test_set_counter(3, 99);
            rustauto_test_set_bitmap(0, 0xff);
            rustauto_test_set_bitmap(4, 0xaa);
        }

        reset_counters();

        unsafe {
            for i in 0..4 {
                assert_eq!(rustauto_test_get_counter(i), 0);
            }
            for i in 0..5 {
                assert_eq!(rustauto_test_get_bitmap(i), 0);
            }
        }
    }

    #[test]
    fn concurrent_updates_and_dumps_do_not_corrupt_header_or_deadlock() {
        let _guard = TEST_MUTEX.lock().unwrap();
        let required = buffer_size();
        let barrier = Arc::new(Barrier::new(4));

        let mut handles = Vec::new();
        // Two writer threads simulating concurrent cores/ISRs updating counters & resetting.
        for tid in 0..2u64 {
            let b = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                b.wait();
                for iter in 0..400u64 {
                    unsafe {
                        rustauto_test_set_counter((iter as usize) % 4, tid * 1000 + iter);
                        rustauto_test_set_bitmap((iter as usize) % 5, (iter & 0xff) as u8);
                    }
                    if iter % 50 == 0 {
                        reset_counters();
                    }
                }
            }));
        }

        // One full-buffer reader thread.
        {
            let b = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                b.wait();
                let mut buf = vec![0u8; required];
                for _ in 0..300 {
                    let n = write_buffer(&mut buf).unwrap();
                    assert_eq!(n, required);
                    let m = u64::from_le_bytes(buf[0..8].try_into().unwrap());
                    let v = u64::from_le_bytes(buf[8..16].try_into().unwrap());
                    assert_eq!(m, magic());
                    assert_eq!(v, 10);
                }
            }));
        }

        // One streaming reader thread whose sink also calls `buffer_size()` (re-entrancy check).
        {
            let b = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                b.wait();
                let mut scratch = [0u8; 32];
                for _ in 0..200 {
                    let mut out = Vec::with_capacity(required);
                    let n = stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
                        // Verify sink is called without holding lock (re-entrant call succeeds).
                        assert_eq!(buffer_size(), required);
                        out.extend_from_slice(chunk);
                        Ok(())
                    })
                    .unwrap();
                    assert_eq!(n, required);
                    let m = u64::from_le_bytes(out[0..8].try_into().unwrap());
                    let v = u64::from_le_bytes(out[8..16].try_into().unwrap());
                    assert_eq!(m, magic());
                    assert_eq!(v, 10);
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn write_buffer_locks_once_for_mutable_segments_only() {
        let _guard = TEST_MUTEX.lock().unwrap();
        let required = buffer_size();
        // Synthetic host_sections.c layout:
        // seg 0 header: 128 B, seg 1 data: 96 B, seg 2 data pad: 0 B,
        // seg 3 cnts (mutable): 32 B, seg 4 cnts pad: 0 B,
        // seg 5 bits (mutable): 5 B, seg 6 bits pad: 3 B,
        // seg 7 names: 13 B, seg 8 names pad: 3 B.
        const MUTABLE_BYTES: u64 = 32 + 5;
        let expected_immutable_bytes = (required as u64) - MUTABLE_BYTES;

        unsafe {
            rustauto_test_reset_lock_stats();
        }

        let mut buf = vec![0u8; required];
        let written = write_buffer(&mut buf).unwrap();
        assert_eq!(written, required);

        unsafe {
            assert_eq!(
                rustauto_test_get_lock_count(),
                1,
                "write_buffer must acquire g_profile_lock exactly once for mutable snapshot"
            );
            assert_eq!(
                rustauto_test_get_locked_copy_bytes(),
                MUTABLE_BYTES,
                "write_buffer must copy only __llvm_prf_cnts and __llvm_prf_bits under lock"
            );
            assert_eq!(
                rustauto_test_get_unlocked_copy_bytes(),
                expected_immutable_bytes,
                "write_buffer must copy immutable segments and padding lock-free"
            );
            assert_eq!(rustauto_test_is_prof_locked(), 0);
        }
    }

    #[test]
    fn stream_chunks_skips_lock_on_immutable_only_chunks() {
        let _guard = TEST_MUTEX.lock().unwrap();
        let required = buffer_size();
        // Synthetic host_sections.c mutable byte ranges:
        // seg 3 (__llvm_prf_cnts): [224, 256)
        // seg 5 (__llvm_prf_bits): [256, 261)
        const CNTS_START: usize = 128 + 96;
        const CNTS_END: usize = CNTS_START + 32;
        const BITS_START: usize = CNTS_END;
        const BITS_END: usize = BITS_START + 5;
        const MUTABLE_BYTES: u64 = 32 + 5;
        let expected_immutable_bytes = (required as u64) - MUTABLE_BYTES;

        for chunk_size in [1usize, 7, 16, 32, 64, required] {
            unsafe {
                rustauto_test_reset_lock_stats();
            }

            let mut scratch = vec![0u8; chunk_size];
            let mut offset = 0usize;
            let mut prev_locks = 0u64;
            let mut immutable_only_chunks = 0usize;
            let mut mutable_overlapping_chunks = 0usize;

            let streamed = stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
                let start = offset;
                let end = offset + chunk.len();
                offset = end;

                let cur_locks = unsafe { rustauto_test_get_lock_count() };
                let delta_locks = cur_locks - prev_locks;
                prev_locks = cur_locks;

                assert_eq!(
                    unsafe { rustauto_test_is_prof_locked() },
                    0,
                    "sink must never be invoked while g_profile_lock is held"
                );

                let overlaps_cnts = start < CNTS_END && end > CNTS_START;
                let overlaps_bits = start < BITS_END && end > BITS_START;
                if overlaps_cnts || overlaps_bits {
                    mutable_overlapping_chunks += 1;
                    assert!(
                        delta_locks >= 1,
                        "expected lock acquisition for mutable chunk [{start}, {end}) (chunk_size={chunk_size})"
                    );
                } else {
                    immutable_only_chunks += 1;
                    assert_eq!(
                        delta_locks, 0,
                        "immutable-only chunk [{start}, {end}) must not acquire g_profile_lock (chunk_size={chunk_size})"
                    );
                }
                Ok(())
            })
            .unwrap();

            assert_eq!(streamed, required);
            assert!(mutable_overlapping_chunks >= 1);
            if chunk_size <= 64 {
                assert!(
                    immutable_only_chunks >= 1,
                    "expected at least one immutable-only chunk for chunk_size={chunk_size}"
                );
            }

            unsafe {
                assert_eq!(
                    rustauto_test_get_locked_copy_bytes(),
                    MUTABLE_BYTES,
                    "stream_chunks must copy only mutable bytes under lock (chunk_size={chunk_size})"
                );
                assert_eq!(
                    rustauto_test_get_unlocked_copy_bytes(),
                    expected_immutable_bytes,
                    "stream_chunks must copy immutable bytes lock-free (chunk_size={chunk_size})"
                );
                assert_eq!(rustauto_test_is_prof_locked(), 0);
            }
        }
    }
}
