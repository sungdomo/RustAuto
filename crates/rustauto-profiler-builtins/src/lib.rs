#![no_std]
#![feature(profiler_runtime)]
#![profiler_runtime]

//! Minimal `#![no_std]` profiler runtime anchor for RustAuto targets.
//!
//! Actual raw profile serialization is provided by `libclang_rt.profile.a`
//! (`runtime/c/src/profile_baremetal.c`), keeping zero overhead when unused.
//! The safe user-facing Rust API is provided by `crates/rustauto-profile`.

#[unsafe(no_mangle)]
pub static __llvm_profile_runtime: i32 = 0;
