#![no_std]

//! Low-level `#![no_std]` HAL for Infineon TriCore TC1.6.2 / TC1.8 (AURIX TC3xx / TC4xx).
//!
//! CSFR addresses verified against Infineon TriCore TC1.8 Architecture Manual
//! Volume 1, Section 15, Table 31 (V1.0.0, 2024-02-14).

/// Named Core Special Function Register (CSFR) offsets for `mfcr` / `mtcr` / `mfdcr` / `mtdcr`.
pub mod csfr {
    // Core control & context
    pub const PCXI: u16 = 0xFE00;
    pub const PSW: u16 = 0xFE04;
    pub const PC: u16 = 0xFE08;
    pub const CORECON: u16 = 0xFE14;
    pub const CPU_ID: u16 = 0xFE18;
    pub const CORE_ID: u16 = 0xFE1C;
    pub const BIV: u16 = 0xFE20;
    pub const BTV: u16 = 0xFE24;
    pub const ISP: u16 = 0xFE28;
    pub const ICR: u16 = 0xFE2C;
    pub const PPRS: u16 = 0xFE34;
    pub const FCX: u16 = 0xFE38;
    pub const LCX: u16 = 0xFE3C;
    pub const BOOTCON: u16 = 0xFE60;
    pub const CCON: u16 = 0xFE68;
    pub const TCCON: u16 = 0xFE6C;

    // Performance counters
    pub const CCTRL: u16 = 0xFC00;
    pub const CCNT: u16 = 0xFC04;
    pub const ICNT: u16 = 0xFC08;

    // Floating-point trap registers
    pub const FPU_TRAP_CON: u16 = 0xA000;
    pub const FPU_TRAP_PC: u16 = 0xA004;
    pub const FPU_TRAP_OPC: u16 = 0xA008;
    pub const FPU_SYNC_TRAP_CON: u16 = 0xA030;
    pub const FPU_SYNC_TRAP_OPC: u16 = 0xA034;

    // Real-time virtualization registers (TC1.8 hypervisor only)
    pub const VCON0: u16 = 0xB000;
    pub const VCON1: u16 = 0xB004;
    pub const VCON2: u16 = 0xB008;
    pub const BHV: u16 = 0xB010;
    pub const VM0_ICR: u16 = 0xB100;
    pub const VM1_ICR: u16 = 0xB104;
    pub const VM2_ICR: u16 = 0xB108;
    pub const VM3_ICR: u16 = 0xB10C;
    pub const VM4_ICR: u16 = 0xB110;
    pub const VM5_ICR: u16 = 0xB114;
    pub const VM6_ICR: u16 = 0xB118;
    pub const VM7_ICR: u16 = 0xB11C;
    pub const VM0_PETHRESH: u16 = 0xB200;
    pub const VM1_PETHRESH: u16 = 0xB204;
    pub const VM2_PETHRESH: u16 = 0xB208;
    pub const VM3_PETHRESH: u16 = 0xB20C;
    pub const VM4_PETHRESH: u16 = 0xB210;
    pub const VM5_PETHRESH: u16 = 0xB214;
    pub const VM6_PETHRESH: u16 = 0xB218;
    pub const VM7_PETHRESH: u16 = 0xB21C;
}

/// Read a 32-bit CSFR via `mfcr d[c], const16`.
///
/// # Safety
/// Reading certain CSFRs requires supervisor or hypervisor privileges.
#[inline(always)]
pub unsafe fn mfcr<const ADDR: u16>() -> u32 {
    let val: u32;
    unsafe {
        core::arch::asm!(
            "mfcr {dst}, {addr}",
            dst = out(reg_data) val,
            addr = const ADDR,
            options(nomem, nostack, preserves_flags),
        );
    }
    val
}

/// Write a 32-bit CSFR via `mtcr const16, d[a]`.
///
/// # Safety
/// Writing CSFRs alters core execution, protection, FPU, or interrupt state.
#[inline(always)]
pub unsafe fn mtcr<const ADDR: u16>(val: u32) {
    unsafe {
        core::arch::asm!(
            "mtcr {addr}, {src}",
            addr = const ADDR,
            src = in(reg_data) val,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Read a 64-bit double CSFR pair via `mfdcr e[c], const16` (TC1.8 `+hv`).
///
/// # Safety
/// Requires TC1.8 virtualization (`+hv`) and hypervisor privilege.
#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn mfdcr<const ADDR: u16>() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        core::arch::asm!(
            "mfdcr e2, {addr}",
            addr = const ADDR,
            out("d2") lo,
            out("d3") hi,
            options(nomem, nostack, preserves_flags),
        );
    }
    (lo as u64) | ((hi as u64) << 32)
}

/// Write a 64-bit double CSFR pair via `mtdcr const16, e[a]` (TC1.8 `+hv`).
///
/// # Safety
/// Requires TC1.8 virtualization (`+hv`) and hypervisor privilege.
#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn mtdcr<const ADDR: u16>(val: u64) {
    let lo = val as u32;
    let hi = (val >> 32) as u32;
    unsafe {
        core::arch::asm!(
            "mtdcr {addr}, e2",
            addr = const ADDR,
            in("d2") lo,
            in("d3") hi,
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub fn dsync() {
    unsafe { core::arch::asm!("dsync", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn isync() {
    unsafe { core::arch::asm!("isync", options(nomem, nostack, preserves_flags)) }
}

#[cfg(target_feature = "tc18")]
#[inline(always)]
pub fn lsync() {
    unsafe { core::arch::asm!("lsync", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn enable() {
    unsafe { core::arch::asm!("enable", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn disable() {
    unsafe { core::arch::asm!("disable", options(nomem, nostack, preserves_flags)) }
}

/// Save previous interrupt enable state (`ICR.IE`) and disable interrupts.
#[inline(always)]
pub unsafe fn disable_and_save() -> u32 {
    let prev: u32;
    unsafe {
        core::arch::asm!(
            "disable {dst}",
            dst = out(reg_data) prev,
            options(nomem, nostack, preserves_flags),
        );
    }
    prev
}

/// Restore previous interrupt enable state returned by [`disable_and_save`].
#[inline(always)]
pub unsafe fn restore(prev: u32) {
    unsafe {
        core::arch::asm!(
            "restore {src}",
            src = in(reg_data) prev,
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn wait() {
    unsafe { core::arch::asm!("wait", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn debug() {
    unsafe { core::arch::asm!("debug", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn syscall<const TIN: u16>() {
    const {
        assert!(TIN < 512, "syscall TIN must be in 0..511");
    }
    unsafe {
        core::arch::asm!(
            "syscall {tin}",
            tin = const TIN,
            options(nomem, nostack),
        );
    }
}

#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn hvcall<const TIN: u16>() {
    const {
        assert!(TIN < 512, "hvcall TIN must be in 0..511");
    }
    unsafe {
        core::arch::asm!(
            "hvcall {tin}",
            tin = const TIN,
            options(nomem, nostack),
        );
    }
}

#[inline(always)]
pub unsafe fn cachea_i(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachea.i [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn cachea_w(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachea.w [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn cachea_wi(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachea.wi [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn cachei_i(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachei.i [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn cachei_w(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachei.w [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub unsafe fn cachei_wi(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachei.wi [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn cachea_wi_vm(addr: *const u8) {
    unsafe {
        core::arch::asm!(
            "cachea.wi.vm [{addr}]0",
            addr = in(reg_addr) addr,
            options(nostack, preserves_flags),
        );
    }
}

/// Generates a hardware interrupt/trap trampoline (`svlcx` + `call` + `rslcx` + `rfe`).
#[macro_export]
macro_rules! tricore_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        $vis unsafe extern "C" fn $isr() {
            core::arch::naked_asm!(
                "svlcx",
                "call {handler}",
                "rslcx",
                "rfe",
                handler = sym $handler,
            );
        }
    };
}

/// Generates a TC1.8 hypervisor trap/interrupt trampoline (`svlcx` + `call` + `rslcx` + `rfh`).
#[macro_export]
macro_rules! tricore_hv_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        $vis unsafe extern "C" fn $isr() {
            core::arch::naked_asm!(
                "svlcx",
                "call {handler}",
                "rslcx",
                "rfh",
                handler = sym $handler,
            );
        }
    };
}

/// Packed 16-bit halfword and Q-format fractional DSP wrappers.
pub mod dsp {
    /// Packed two-lane 16-bit wrapping addition (`add.h`).
    #[inline(always)]
    pub fn add_h(a: u32, b: u32) -> u32 {
        let out: u32;
        unsafe {
            core::arch::asm!(
                "add.h {dst}, {a}, {b}",
                dst = out(reg_data) out,
                a = in(reg_data) a,
                b = in(reg_data) b,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        out
    }

    /// Packed two-lane 16-bit wrapping subtraction (`sub.h`).
    #[inline(always)]
    pub fn sub_h(a: u32, b: u32) -> u32 {
        let out: u32;
        unsafe {
            core::arch::asm!(
                "sub.h {dst}, {a}, {b}",
                dst = out(reg_data) out,
                a = in(reg_data) a,
                b = in(reg_data) b,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        out
    }

    /// Packed two-lane 16-bit signed saturating addition (`adds.h`).
    #[inline(always)]
    pub fn adds_h(a: u32, b: u32) -> u32 {
        let out: u32;
        unsafe {
            core::arch::asm!(
                "adds.h {dst}, {a}, {b}",
                dst = out(reg_data) out,
                a = in(reg_data) a,
                b = in(reg_data) b,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        out
    }

    /// Packed two-lane 16-bit signed saturating subtraction (`subs.h`).
    #[inline(always)]
    pub fn subs_h(a: u32, b: u32) -> u32 {
        let out: u32;
        unsafe {
            core::arch::asm!(
                "subs.h {dst}, {a}, {b}",
                dst = out(reg_data) out,
                a = in(reg_data) a,
                b = in(reg_data) b,
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        out
    }

    /// 32x32 fractional multiply (`mul.q d[c], d[a], d[b], n`) with left-shift `n` (0 or 1).
    #[inline(always)]
    pub fn mul_q<const SHIFT: u8>(a: i32, b: i32) -> i32 {
        const {
            assert!(SHIFT <= 1, "mul.q shift must be 0 or 1");
        }
        let out: i32;
        unsafe {
            core::arch::asm!(
                "mul.q {dst}, {a}, {b}, {n}",
                dst = out(reg_data) out,
                a = in(reg_data) a,
                b = in(reg_data) b,
                n = const SHIFT,
                options(pure, nomem, nostack),
            );
        }
        out
    }

    /// Fractional multiply-add (`madd.q d[c], d[d], d[a], d[b], n`).
    #[inline(always)]
    pub fn madd_q<const SHIFT: u8>(acc: i32, a: i32, b: i32) -> i32 {
        const {
            assert!(SHIFT <= 1, "madd.q shift must be 0 or 1");
        }
        let out: i32;
        unsafe {
            core::arch::asm!(
                "madd.q {dst}, {acc}, {a}, {b}, {n}",
                dst = out(reg_data) out,
                acc = in(reg_data) acc,
                a = in(reg_data) a,
                b = in(reg_data) b,
                n = const SHIFT,
                options(pure, nomem, nostack),
            );
        }
        out
    }

    /// Fractional multiply-subtract (`msub.q d[c], d[d], d[a], d[b], n`).
    #[inline(always)]
    pub fn msub_q<const SHIFT: u8>(acc: i32, a: i32, b: i32) -> i32 {
        const {
            assert!(SHIFT <= 1, "msub.q shift must be 0 or 1");
        }
        let out: i32;
        unsafe {
            core::arch::asm!(
                "msub.q {dst}, {acc}, {a}, {b}, {n}",
                dst = out(reg_data) out,
                acc = in(reg_data) acc,
                a = in(reg_data) a,
                b = in(reg_data) b,
                n = const SHIFT,
                options(pure, nomem, nostack),
            );
        }
        out
    }

    /// Convert `f32` to Q31 fixed-point truncated toward zero (`ftoq31z`).
    #[cfg(target_feature = "fpu")]
    #[inline(always)]
    pub fn ftoq31z(val: f32, scale: i32) -> i32 {
        let out: i32;
        unsafe {
            core::arch::asm!(
                "ftoq31z {dst}, {val}, {scale}",
                dst = out(reg_data) out,
                val = in(reg_data) val,
                scale = in(reg_data) scale,
                options(pure, nomem, nostack),
            );
        }
        out
    }

    /// Convert Q31 fixed-point to `f32` (`q31tof`).
    #[cfg(target_feature = "fpu")]
    #[inline(always)]
    pub fn q31tof(val: i32, scale: i32) -> f32 {
        let out: f32;
        unsafe {
            core::arch::asm!(
                "q31tof {dst}, {val}, {scale}",
                dst = out(reg_data) out,
                val = in(reg_data) val,
                scale = in(reg_data) scale,
                options(pure, nomem, nostack),
            );
        }
        out
    }
}
