#![no_std]
#![feature(profiler_runtime)]
#![profiler_runtime]

//! Minimal `#![no_std]` profiler runtime anchor and safe bindings for RustAuto targets.
//! Actual raw profile serialization is provided by `libclang_rt.profile.a`
//! (`runtime/c/src/profile_baremetal.c`), keeping zero overhead when unused.

use core::ffi::c_void;
use core::fmt;
use core::slice;

#[unsafe(no_mangle)]
pub static __llvm_profile_runtime: i32 = 0;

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
    BufferTooSmall { required: usize, available: usize },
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
    InvalidScratchBuffer,
    Sink(E),
    RuntimeError(i32),
}

#[inline]
pub fn magic() -> u64 {
    unsafe { __llvm_profile_get_magic() }
}

#[inline]
pub fn version() -> u64 {
    unsafe { __llvm_profile_get_version() }
}

#[inline]
pub fn buffer_size() -> usize {
    unsafe { __llvm_profile_get_size_for_buffer() as usize }
}

#[inline]
pub fn reset_counters() {
    unsafe { rustauto_profile_reset_counters() }
}

pub fn write_buffer(buf: &mut [u8]) -> Result<usize, ProfileError> {
    let required = buffer_size();
    if buf.len() < required {
        return Err(ProfileError::BufferTooSmall {
            required,
            available: buf.len(),
        });
    }
    let mut written: usize = 0;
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

unsafe extern "C" fn stream_trampoline<F, E>(
    chunk: *const u8,
    len: usize,
    ctx: *mut c_void,
) -> i32
where
    F: FnMut(&[u8]) -> Result<(), E>,
{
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
