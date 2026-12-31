#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Low-level `#![no_std]` HAL for Infineon TriCore TC1.6.2 / TC1.8 (AURIX TC3xx / TC4xx).
//!
//! CSFR addresses verified against Infineon TriCore TC1.8 Architecture Manual
//! Volume 1, Section 15, Table 31 (V1.0.0, 2024-02-14).

pub mod bringup;
pub mod cache;
pub mod clock;
pub mod endinit;
pub mod ir;
pub mod mpu;
pub mod mtu;
pub mod placement;
pub mod pmu;
pub mod smp;
pub mod smu;
pub mod trap;
pub mod watchdog;

pub use trap::{TrapClass, TrapInfo};

/// Named Core Special Function Register (CSFR) offsets for `mfcr` / `mtcr` / `mfdcr` / `mtdcr`.
pub mod csfr {
    // Core control & context
    /// Previous Context Information register (`0xFE00`).
    pub const PCXI: u16 = 0xFE00;
    /// Program Status Word (`0xFE04`).
    pub const PSW: u16 = 0xFE04;
    /// Program Counter (`0xFE08`).
    pub const PC: u16 = 0xFE08;
    /// Core Configuration Register (`0xFE14`, TC1.8 name for `SYSCON`).
    pub const CORECON: u16 = 0xFE14;
    /// System Configuration Register (`0xFE14`, TC1.6.2 alias of `CORECON`).
    pub const SYSCON: u16 = 0xFE14;
    /// CPU Identification Register (`0xFE18`).
    pub const CPU_ID: u16 = 0xFE18;
    /// Core Identification Register (`0xFE1C`).
    pub const CORE_ID: u16 = 0xFE1C;
    /// Base Interrupt Vector Table Pointer (`0xFE20`).
    pub const BIV: u16 = 0xFE20;
    /// Base Trap Vector Table Pointer (`0xFE24`).
    pub const BTV: u16 = 0xFE24;
    /// Interrupt Stack Pointer (`0xFE28`).
    pub const ISP: u16 = 0xFE28;
    /// Interrupt Control Register (`0xFE2C`).
    pub const ICR: u16 = 0xFE2C;
    /// Previous Protection Register Set (`0xFE34`).
    pub const PPRS: u16 = 0xFE34;
    /// Free CSA List Head Pointer (`0xFE38`).
    pub const FCX: u16 = 0xFE38;
    /// Free CSA List Limit Pointer (`0xFE3C`).
    pub const LCX: u16 = 0xFE3C;
    /// Boot Control Register (`0xFE60`).
    pub const BOOTCON: u16 = 0xFE60;
    /// Cache Control Register (`0xFE68`).
    pub const CCON: u16 = 0xFE68;
    /// Temporal Protection / Timer Control Register (`0xFE6C`).
    pub const TCCON: u16 = 0xFE6C;

    // Cache & memory fault/trap registers (TC1.6.2 / TC1.8)
    /// Data Memory Control Register 2 (`0x9000`, read-only cache/scratchpad sizes).
    pub const DCON2: u16 = 0x9000;
    /// Data Memory Control Register 1 (`0x9008`).
    pub const DCON1: u16 = 0x9008;
    /// Data Synchronous Trap Register (`0x9010`).
    pub const DSTR: u16 = 0x9010;
    /// Data Asynchronous Trap Register (`0x9018`).
    pub const DATR: u16 = 0x9018;
    /// Data Error Address Register (`0x901C`).
    pub const DEADD: u16 = 0x901C;
    /// Data Memory Control Register 0 (`0x9040`, `DCBYP` in bit 1).
    pub const DCON0: u16 = 0x9040;
    /// Program Synchronous Trap Register (`0x9200`).
    pub const PSTR: u16 = 0x9200;
    /// Program Memory Control Register 1 (`0x9204`, `PCINV` in bit 0, `PBINV` in bit 1).
    pub const PCON1: u16 = 0x9204;
    /// Program Memory Control Register 2 (`0x9208`, read-only cache/scratchpad sizes).
    pub const PCON2: u16 = 0x9208;
    /// Program Memory Control Register 0 (`0x920C`, `PCBYP` in bit 1).
    pub const PCON0: u16 = 0x920C;
    /// Program Integrity Error Address Register (`0x9210`).
    pub const PIEAR: u16 = 0x9210;

    // Memory Protection Unit (MPU) Data Protection Range registers (DPR0..DPR17)
    /// Data Protection Range 0 Lower Bound (`0xC000`).
    pub const DPR0_L: u16 = 0xC000;
    /// Data Protection Range 0 Upper Bound (`0xC004`).
    pub const DPR0_U: u16 = 0xC004;
    /// Data Protection Range 1 Lower Bound (`0xC008`).
    pub const DPR1_L: u16 = 0xC008;
    /// Data Protection Range 1 Upper Bound (`0xC00C`).
    pub const DPR1_U: u16 = 0xC00C;
    /// Data Protection Range 2 Lower Bound (`0xC010`).
    pub const DPR2_L: u16 = 0xC010;
    /// Data Protection Range 2 Upper Bound (`0xC014`).
    pub const DPR2_U: u16 = 0xC014;
    /// Data Protection Range 3 Lower Bound (`0xC018`).
    pub const DPR3_L: u16 = 0xC018;
    /// Data Protection Range 3 Upper Bound (`0xC01C`).
    pub const DPR3_U: u16 = 0xC01C;
    /// Data Protection Range 4 Lower Bound (`0xC020`).
    pub const DPR4_L: u16 = 0xC020;
    /// Data Protection Range 4 Upper Bound (`0xC024`).
    pub const DPR4_U: u16 = 0xC024;
    /// Data Protection Range 5 Lower Bound (`0xC028`).
    pub const DPR5_L: u16 = 0xC028;
    /// Data Protection Range 5 Upper Bound (`0xC02C`).
    pub const DPR5_U: u16 = 0xC02C;
    /// Data Protection Range 6 Lower Bound (`0xC030`).
    pub const DPR6_L: u16 = 0xC030;
    /// Data Protection Range 6 Upper Bound (`0xC034`).
    pub const DPR6_U: u16 = 0xC034;
    /// Data Protection Range 7 Lower Bound (`0xC038`).
    pub const DPR7_L: u16 = 0xC038;
    /// Data Protection Range 7 Upper Bound (`0xC03C`).
    pub const DPR7_U: u16 = 0xC03C;
    /// Data Protection Range 8 Lower Bound (`0xC040`).
    pub const DPR8_L: u16 = 0xC040;
    /// Data Protection Range 8 Upper Bound (`0xC044`).
    pub const DPR8_U: u16 = 0xC044;
    /// Data Protection Range 9 Lower Bound (`0xC048`).
    pub const DPR9_L: u16 = 0xC048;
    /// Data Protection Range 9 Upper Bound (`0xC04C`).
    pub const DPR9_U: u16 = 0xC04C;
    /// Data Protection Range 10 Lower Bound (`0xC050`).
    pub const DPR10_L: u16 = 0xC050;
    /// Data Protection Range 10 Upper Bound (`0xC054`).
    pub const DPR10_U: u16 = 0xC054;
    /// Data Protection Range 11 Lower Bound (`0xC058`).
    pub const DPR11_L: u16 = 0xC058;
    /// Data Protection Range 11 Upper Bound (`0xC05C`).
    pub const DPR11_U: u16 = 0xC05C;
    /// Data Protection Range 12 Lower Bound (`0xC060`).
    pub const DPR12_L: u16 = 0xC060;
    /// Data Protection Range 12 Upper Bound (`0xC064`).
    pub const DPR12_U: u16 = 0xC064;
    /// Data Protection Range 13 Lower Bound (`0xC068`).
    pub const DPR13_L: u16 = 0xC068;
    /// Data Protection Range 13 Upper Bound (`0xC06C`).
    pub const DPR13_U: u16 = 0xC06C;
    /// Data Protection Range 14 Lower Bound (`0xC070`).
    pub const DPR14_L: u16 = 0xC070;
    /// Data Protection Range 14 Upper Bound (`0xC074`).
    pub const DPR14_U: u16 = 0xC074;
    /// Data Protection Range 15 Lower Bound (`0xC078`).
    pub const DPR15_L: u16 = 0xC078;
    /// Data Protection Range 15 Upper Bound (`0xC07C`).
    pub const DPR15_U: u16 = 0xC07C;
    /// Data Protection Range 16 Lower Bound (`0xC080`).
    pub const DPR16_L: u16 = 0xC080;
    /// Data Protection Range 16 Upper Bound (`0xC084`).
    pub const DPR16_U: u16 = 0xC084;
    /// Data Protection Range 17 Lower Bound (`0xC088`).
    pub const DPR17_L: u16 = 0xC088;
    /// Data Protection Range 17 Upper Bound (`0xC08C`).
    pub const DPR17_U: u16 = 0xC08C;

    // Memory Protection Unit (MPU) Code Protection Range registers (CPR0..CPR9)
    /// Code Protection Range 0 Lower Bound (`0xD000`).
    pub const CPR0_L: u16 = 0xD000;
    /// Code Protection Range 0 Upper Bound (`0xD004`).
    pub const CPR0_U: u16 = 0xD004;
    /// Code Protection Range 1 Lower Bound (`0xD008`).
    pub const CPR1_L: u16 = 0xD008;
    /// Code Protection Range 1 Upper Bound (`0xD00C`).
    pub const CPR1_U: u16 = 0xD00C;
    /// Code Protection Range 2 Lower Bound (`0xD010`).
    pub const CPR2_L: u16 = 0xD010;
    /// Code Protection Range 2 Upper Bound (`0xD014`).
    pub const CPR2_U: u16 = 0xD014;
    /// Code Protection Range 3 Lower Bound (`0xD018`).
    pub const CPR3_L: u16 = 0xD018;
    /// Code Protection Range 3 Upper Bound (`0xD01C`).
    pub const CPR3_U: u16 = 0xD01C;
    /// Code Protection Range 4 Lower Bound (`0xD020`).
    pub const CPR4_L: u16 = 0xD020;
    /// Code Protection Range 4 Upper Bound (`0xD024`).
    pub const CPR4_U: u16 = 0xD024;
    /// Code Protection Range 5 Lower Bound (`0xD028`).
    pub const CPR5_L: u16 = 0xD028;
    /// Code Protection Range 5 Upper Bound (`0xD02C`).
    pub const CPR5_U: u16 = 0xD02C;
    /// Code Protection Range 6 Lower Bound (`0xD030`).
    pub const CPR6_L: u16 = 0xD030;
    /// Code Protection Range 6 Upper Bound (`0xD034`).
    pub const CPR6_U: u16 = 0xD034;
    /// Code Protection Range 7 Lower Bound (`0xD038`).
    pub const CPR7_L: u16 = 0xD038;
    /// Code Protection Range 7 Upper Bound (`0xD03C`).
    pub const CPR7_U: u16 = 0xD03C;
    /// Code Protection Range 8 Lower Bound (`0xD040`).
    pub const CPR8_L: u16 = 0xD040;
    /// Code Protection Range 8 Upper Bound (`0xD044`).
    pub const CPR8_U: u16 = 0xD044;
    /// Code Protection Range 9 Lower Bound (`0xD048`).
    pub const CPR9_L: u16 = 0xD048;
    /// Code Protection Range 9 Upper Bound (`0xD04C`).
    pub const CPR9_U: u16 = 0xD04C;

    // Memory Protection Unit (MPU) Protection Set Enable registers (Sets 0..3)
    /// Code Protection Execute Enable Register Set 0 (`0xE000`).
    pub const CPXE_0: u16 = 0xE000;
    /// Code Protection Execute Enable Register Set 1 (`0xE004`).
    pub const CPXE_1: u16 = 0xE004;
    /// Code Protection Execute Enable Register Set 2 (`0xE008`).
    pub const CPXE_2: u16 = 0xE008;
    /// Code Protection Execute Enable Register Set 3 (`0xE00C`).
    pub const CPXE_3: u16 = 0xE00C;
    /// Data Protection Read Enable Register Set 0 (`0xE010`).
    pub const DPRE_0: u16 = 0xE010;
    /// Data Protection Read Enable Register Set 1 (`0xE014`).
    pub const DPRE_1: u16 = 0xE014;
    /// Data Protection Read Enable Register Set 2 (`0xE018`).
    pub const DPRE_2: u16 = 0xE018;
    /// Data Protection Read Enable Register Set 3 (`0xE01C`).
    pub const DPRE_3: u16 = 0xE01C;
    /// Data Protection Write Enable Register Set 0 (`0xE020`).
    pub const DPWE_0: u16 = 0xE020;
    /// Data Protection Write Enable Register Set 1 (`0xE024`).
    pub const DPWE_1: u16 = 0xE024;
    /// Data Protection Write Enable Register Set 2 (`0xE028`).
    pub const DPWE_2: u16 = 0xE028;
    /// Data Protection Write Enable Register Set 3 (`0xE02C`).
    pub const DPWE_3: u16 = 0xE02C;

    // Performance counters
    /// Counter Control Register (`0xFC00`).
    pub const CCTRL: u16 = 0xFC00;
    /// CPU Clock Cycle Counter (`0xFC04`).
    pub const CCNT: u16 = 0xFC04;
    /// Instruction Counter (`0xFC08`).
    pub const ICNT: u16 = 0xFC08;

    // Floating-point trap registers
    /// FPU Trap Control Register (`0xA000`).
    pub const FPU_TRAP_CON: u16 = 0xA000;
    /// FPU Trap Program Counter (`0xA004`).
    pub const FPU_TRAP_PC: u16 = 0xA004;
    /// FPU Trap Opcode Register (`0xA008`).
    pub const FPU_TRAP_OPC: u16 = 0xA008;
    /// FPU Synchronous Trap Control Register (`0xA030`).
    pub const FPU_SYNC_TRAP_CON: u16 = 0xA030;
    /// FPU Synchronous Trap Opcode Register (`0xA034`).
    pub const FPU_SYNC_TRAP_OPC: u16 = 0xA034;

    // Real-time virtualization registers (TC1.8 hypervisor only)
    /// Virtualization Control Register 0 (`0xB000`, TC1.8 `+hv`).
    pub const VCON0: u16 = 0xB000;
    /// Virtualization Control Register 1 (`0xB004`, TC1.8 `+hv`).
    pub const VCON1: u16 = 0xB004;
    /// Virtualization Control Register 2 (`0xB008`, TC1.8 `+hv`).
    pub const VCON2: u16 = 0xB008;
    /// Base Hypervisor Vector Table Pointer (`0xB010`, TC1.8 `+hv`).
    pub const BHV: u16 = 0xB010;
    /// VM0 Interrupt Control Register (`0xB100`, TC1.8 `+hv`).
    pub const VM0_ICR: u16 = 0xB100;
    /// VM1 Interrupt Control Register (`0xB104`, TC1.8 `+hv`).
    pub const VM1_ICR: u16 = 0xB104;
    /// VM2 Interrupt Control Register (`0xB108`, TC1.8 `+hv`).
    pub const VM2_ICR: u16 = 0xB108;
    /// VM3 Interrupt Control Register (`0xB10C`, TC1.8 `+hv`).
    pub const VM3_ICR: u16 = 0xB10C;
    /// VM4 Interrupt Control Register (`0xB110`, TC1.8 `+hv`).
    pub const VM4_ICR: u16 = 0xB110;
    /// VM5 Interrupt Control Register (`0xB114`, TC1.8 `+hv`).
    pub const VM5_ICR: u16 = 0xB114;
    /// VM6 Interrupt Control Register (`0xB118`, TC1.8 `+hv`).
    pub const VM6_ICR: u16 = 0xB118;
    /// VM7 Interrupt Control Register (`0xB11C`, TC1.8 `+hv`).
    pub const VM7_ICR: u16 = 0xB11C;
    /// VM0 Priority Escalation Threshold (`0xB200`, TC1.8 `+hv`).
    pub const VM0_PETHRESH: u16 = 0xB200;
    /// VM1 Priority Escalation Threshold (`0xB204`, TC1.8 `+hv`).
    pub const VM1_PETHRESH: u16 = 0xB204;
    /// VM2 Priority Escalation Threshold (`0xB208`, TC1.8 `+hv`).
    pub const VM2_PETHRESH: u16 = 0xB208;
    /// VM3 Priority Escalation Threshold (`0xB20C`, TC1.8 `+hv`).
    pub const VM3_PETHRESH: u16 = 0xB20C;
    /// VM4 Priority Escalation Threshold (`0xB210`, TC1.8 `+hv`).
    pub const VM4_PETHRESH: u16 = 0xB210;
    /// VM5 Priority Escalation Threshold (`0xB214`, TC1.8 `+hv`).
    pub const VM5_PETHRESH: u16 = 0xB214;
    /// VM6 Priority Escalation Threshold (`0xB218`, TC1.8 `+hv`).
    pub const VM6_PETHRESH: u16 = 0xB218;
    /// VM7 Priority Escalation Threshold (`0xB21C`, TC1.8 `+hv`).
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
            options(nostack, preserves_flags),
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
            options(nostack, preserves_flags),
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
            options(nostack, preserves_flags),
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
            options(nostack, preserves_flags),
        );
    }
}

/// Synchronize data memory accesses (`dsync`).
#[inline(always)]
pub fn dsync() {
    unsafe { core::arch::asm!("dsync", options(nostack, preserves_flags)) }
}

/// Synchronize the instruction pipeline (`isync`).
#[inline(always)]
pub fn isync() {
    unsafe { core::arch::asm!("isync", options(nostack, preserves_flags)) }
}

/// Synchronize local memory accesses (`lsync`, TC1.8).
#[cfg(target_feature = "tc18")]
#[inline(always)]
pub fn lsync() {
    unsafe { core::arch::asm!("lsync", options(nostack, preserves_flags)) }
}

/// Enable interrupts (`enable`, sets `ICR.IE = 1`).
///
/// # Safety
/// Requires supervisor or user-1 privilege (depending on `PSW.IO`). Enabling
/// interrupts may immediately vector to pending ISRs, so `BIV` and interrupt
/// handlers must be properly configured.
#[inline(always)]
pub unsafe fn enable() {
    unsafe { core::arch::asm!("enable", options(nostack, preserves_flags)) }
}

/// Disable interrupts (`disable`, clears `ICR.IE = 0`).
///
/// # Safety
/// Requires supervisor or user-1 privilege (depending on `PSW.IO`). Masking
/// interrupts for extended periods can delay fault or watchdog servicing.
#[inline(always)]
pub unsafe fn disable() {
    unsafe { core::arch::asm!("disable", options(nostack, preserves_flags)) }
}

/// Save previous interrupt enable state (`ICR.IE`) and disable interrupts (`disable d[c]`).
///
/// # Safety
/// Requires supervisor or user-1 privilege (depending on `PSW.IO`). The
/// returned state must be passed back to [`restore`] to avoid permanently
/// masking interrupts.
#[inline(always)]
pub unsafe fn disable_and_save() -> u32 {
    let prev: u32;
    unsafe {
        core::arch::asm!(
            "disable {dst}",
            dst = out(reg_data) prev,
            options(nostack, preserves_flags),
        );
    }
    prev
}

/// Restore previous interrupt enable state returned by [`disable_and_save`] (`restore d[a]`).
///
/// # Safety
/// Requires supervisor or user-1 privilege (depending on `PSW.IO`). `prev` must
/// be a value previously returned by [`disable_and_save`]; re-enabling
/// interrupts may immediately vector to pending ISRs.
#[inline(always)]
pub unsafe fn restore(prev: u32) {
    unsafe {
        core::arch::asm!(
            "restore {src}",
            src = in(reg_data) prev,
            options(nostack, preserves_flags),
        );
    }
}

/// Scoped RAII critical-section guard that masks interrupts on entry and
/// restores the prior interrupt enable state (`ICR.IE`) on drop.
///
/// Dropping this guard invokes [`restore`] with the saved state captured by
/// [`disable_and_save`], ensuring interrupts are restored on normal scope exit,
/// early returns, and stack unwinding (`panic = "unwind"`).
///
/// This type is `!Send` and `!Sync` so that an interrupt mask acquired on one
/// core or thread cannot be transferred to another.
#[must_use = "dropping the guard immediately restores the previous interrupt state"]
pub struct CriticalSection {
    saved: u32,
    _not_send: core::marker::PhantomData<*mut ()>,
}

impl CriticalSection {
    /// Enter a critical section by saving the current interrupt enable state
    /// (`ICR.IE`) and disabling interrupts via [`disable_and_save`].
    ///
    /// Interrupts are restored automatically when the returned guard is dropped.
    ///
    /// # Safety
    /// Requires supervisor or user-1 privilege (depending on `PSW.IO`). Masking
    /// interrupts for extended periods can delay fault or watchdog servicing,
    /// and dropping the guard may immediately vector to pending ISRs if
    /// interrupts were previously enabled.
    #[inline(always)]
    pub unsafe fn enter() -> Self {
        let saved = unsafe { disable_and_save() };
        Self {
            saved,
            _not_send: core::marker::PhantomData,
        }
    }

    /// Return the raw interrupt state value captured when entering this
    /// critical section.
    #[inline(always)]
    pub const fn saved_state(&self) -> u32 {
        self.saved
    }
}

impl Drop for CriticalSection {
    #[inline(always)]
    fn drop(&mut self) {
        // SAFETY: `self.saved` was captured by `disable_and_save` in
        // `CriticalSection::enter`, where the caller upheld the privilege
        // requirements for interrupt masking and restoration.
        unsafe { restore(self.saved) };
    }
}

/// Execute closure `f` with interrupts masked, restoring the prior interrupt
/// enable state (`ICR.IE`) when `f` returns or unwinds.
///
/// This is a scoped convenience wrapper around [`CriticalSection::enter`] that
/// guarantees [`restore`] runs on normal exits, early returns, and unwinding
/// panics.
///
/// # Safety
/// Requires supervisor or user-1 privilege (depending on `PSW.IO`). Masking
/// interrupts for extended periods can delay fault or watchdog servicing, and
/// restoring the prior state on exit may immediately vector to pending ISRs.
#[inline(always)]
pub unsafe fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    let _guard = unsafe { CriticalSection::enter() };
    f()
}

/// Halt execution until an enabled interrupt or trap occurs (`wait`).
///
/// # Safety
/// Requires supervisor privilege; calling `wait` with interrupts masked will
/// stall the core indefinitely.
#[inline(always)]
pub unsafe fn wait() {
    unsafe { core::arch::asm!("wait", options(nostack, preserves_flags)) }
}

/// Execute a no-operation instruction (`nop`).
#[inline(always)]
pub fn nop() {
    unsafe { core::arch::asm!("nop", options(nomem, nostack, preserves_flags)) }
}

/// Trigger a hardware debug breakpoint event (`debug`).
#[inline(always)]
pub fn debug() {
    unsafe { core::arch::asm!("debug", options(nostack, preserves_flags)) }
}

/// Atomically swap a 32-bit word in memory with `val` (`swap.w [addr]0, d[a]`),
/// returning the previous value.
///
/// # Safety
/// `addr` must be a valid, 4-byte aligned, readable and writable pointer for
/// the duration of the atomic memory access.
#[inline(always)]
pub unsafe fn swap(addr: *mut u32, mut val: u32) -> u32 {
    unsafe {
        core::arch::asm!(
            "swap.w [{addr}]0, {val}",
            addr = in(reg_addr) addr,
            val = inout(reg_data) val,
            options(nostack, preserves_flags),
        );
    }
    val
}

/// Atomically compare a 32-bit word in memory against `cmp` and, if equal,
/// swap it with `val` (`cmpswap.w [addr]0, E[a]`), returning the previous word
/// value read from memory.
///
/// # Safety
/// `addr` must be a valid, 4-byte aligned, readable and writable pointer for
/// the duration of the atomic memory access.
#[inline(always)]
pub unsafe fn cmpswap(addr: *mut u32, mut val: u32, cmp: u32) -> u32 {
    unsafe {
        core::arch::asm!(
            "cmpswap.w [{addr}]0, e2",
            addr = in(reg_addr) addr,
            inout("d2") val,
            in("d3") cmp,
            options(nostack, preserves_flags),
        );
    }
    val
}

/// Atomically swap masked bits of a 32-bit word in memory (`swapmsk.w [addr]0, E[a]`),
/// replacing bits where `mask` is `1` with the corresponding bits of `val`, and
/// returning the previous word value read from memory.
///
/// # Safety
/// `addr` must be a valid, 4-byte aligned, readable and writable pointer for
/// the duration of the atomic memory access.
#[inline(always)]
pub unsafe fn swapmskw(addr: *mut u32, mut val: u32, mask: u32) -> u32 {
    unsafe {
        core::arch::asm!(
            "swapmsk.w [{addr}]0, e2",
            addr = in(reg_addr) addr,
            inout("d2") val,
            in("d3") mask,
            options(nostack, preserves_flags),
        );
    }
    val
}

/// Atomically load-modify-store masked bits of a 32-bit word in memory
/// (`ldmst [addr]0, E[a]`), updating bits where `mask` is `1` with the
/// corresponding bits of `val`.
///
/// # Safety
/// `addr` must be a valid, 4-byte aligned, readable and writable pointer for
/// the duration of the atomic memory access.
#[inline(always)]
pub unsafe fn ldmst(addr: *mut u32, mask: u32, val: u32) {
    unsafe {
        core::arch::asm!(
            "ldmst [{addr}]0, e2",
            addr = in(reg_addr) addr,
            in("d2") val,
            in("d3") mask,
            options(nostack, preserves_flags),
        );
    }
}

/// Atomically update a bitfield of width `BITS` (`0..=31`) starting at bit
/// `OFFSET` (`0..=31`) in memory with `val` (`imask` + `ldmst`).
///
/// # Safety
/// `addr` must be a valid, 4-byte aligned, readable and writable pointer for
/// the duration of the atomic memory access.
#[inline(always)]
pub unsafe fn imaskldmst<const OFFSET: u8, const BITS: u8>(addr: *mut u32, val: u32) {
    const {
        assert!(OFFSET < 32, "imaskldmst OFFSET must be in 0..31");
        assert!(BITS < 32, "imaskldmst BITS must be in 0..31");
    }
    unsafe {
        core::arch::asm!(
            "imask e2, {val}, {offset}, {bits}",
            "ldmst [{addr}]0, e2",
            val = in(reg_data) val,
            offset = const OFFSET,
            bits = const BITS,
            addr = in(reg_addr) addr,
            out("d2") _,
            out("d3") _,
            options(nostack, preserves_flags),
        );
    }
}

/// Atomically store a single bit `BVAL` (`0` or `1`) at bit position `BPOS`
/// (`0..=7`) of the 18-bit TriCore absolute address `ADDR` (`st.t addr, bpos, bval`).
///
/// # Safety
/// `ADDR` must be a valid 18-bit TriCore absolute memory or peripheral address
/// (`(ADDR & 0x0FFF_C000) == 0`) that is safe to write from the current
/// privilege level.
#[inline(always)]
pub unsafe fn st_t<const ADDR: u32, const BPOS: u8, const BVAL: u8>() {
    const {
        assert!(
            (ADDR & 0x0FFF_C000) == 0,
            "st.t ADDR must be a valid 18-bit TriCore absolute address"
        );
        assert!(BPOS < 8, "st.t BPOS must be in 0..7");
        assert!(BVAL <= 1, "st.t BVAL must be 0 or 1");
    }
    unsafe {
        core::arch::asm!(
            "st.t {addr}, {bpos}, {bval}",
            addr = const ADDR,
            bpos = const BPOS,
            bval = const BVAL,
            options(nostack, preserves_flags),
        );
    }
}

/// Begin Interrupt Service Routine (`bisr priority`, `0..=255`): save the lower
/// context, set `ICR.CCPN = PRIORITY`, and enable interrupts (`ICR.IE = 1`).
///
/// # Safety
/// Requires supervisor privilege, a valid CSA free list (`FCX`/`LCX`) with
/// enough free contexts for the saved lower context, and a matching `rslcx` +
/// `rfe` epilogue. Setting `ICR.IE = 1` at `PRIORITY` may immediately allow
/// higher-priority interrupts to preempt execution.
#[inline(always)]
pub unsafe fn bisr<const PRIORITY: u8>() {
    unsafe {
        core::arch::asm!(
            "bisr {prio}",
            prio = const PRIORITY,
            options(nostack, preserves_flags),
        );
    }
}

/// Raise a TriCore Class-6 System Call trap with Trap Identification Number `TIN` (`0..=511`).
///
/// # Safety
/// `BTV` must point to a valid trap vector table with a Class-6 `syscall`
/// handler that obeys the caller's register and CSA contract.
#[inline(always)]
pub unsafe fn syscall<const TIN: u16>() {
    const {
        assert!(TIN < 512, "syscall TIN must be in 0..511");
    }
    unsafe {
        core::arch::asm!(
            "syscall {tin}",
            tin = const TIN,
            options(nostack),
        );
    }
}

/// Raise a TC1.8 Hypervisor Call trap with Trap Identification Number `TIN` (`0..=511`).
///
/// # Safety
/// Requires TC1.8 virtualization (`+hv`) and a configured hypervisor vector
/// table (`BHV`) with a handler for `TIN`.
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
            options(nostack),
        );
    }
}

/// Invalidate data cache line by address (`cachea.i [addr]0`).
///
/// # Safety
/// `addr` must be a valid address for cache maintenance. Dirty data in the
/// targeted cache line is discarded without write-back, which can cause data
/// loss if the line holds unsynchronized live data.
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

/// Write back data cache line by address (`cachea.w [addr]0`).
///
/// # Safety
/// `addr` must be a valid address for cache maintenance on the target core.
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

/// Write back and invalidate data cache line by address (`cachea.wi [addr]0`).
///
/// # Safety
/// `addr` must be a valid address for cache maintenance on the target core.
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

/// Invalidate data cache line by index (`cachei.i [addr]0`).
///
/// # Safety
/// `addr` must encode a valid data cache way/index. Dirty data in the targeted
/// line is discarded without write-back.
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

/// Write back data cache line by index (`cachei.w [addr]0`).
///
/// # Safety
/// `addr` must encode a valid data cache way/index for the target core.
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

/// Write back and invalidate data cache line by index (`cachei.wi [addr]0`).
///
/// # Safety
/// `addr` must encode a valid data cache way/index for the target core.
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

/// Write back and invalidate VM data cache line by address (`cachea.wi.vm [addr]0`, TC1.8 `+hv`).
///
/// # Safety
/// Requires TC1.8 virtualization (`+hv`) and hypervisor privilege; `addr` must
/// be a valid address for VM cache maintenance.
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
///
/// # Deprecation
/// Prefer native `pub unsafe extern "tricore-interrupt" fn ...()` or
/// `pub unsafe extern "tricore-interrupt-trap" fn ...()` functions instead of
/// this naked trampoline macro. Native interrupt ABIs emit `svlcx`, `rslcx`,
/// and `rfe` directly inside the handler without allocating an extra 64-byte
/// CSA frame for a nested `call`.
///
/// # Safety
/// - **Handler ABI**: `$handler` must have the exact `extern "C" fn()` signature
///   (enforced at compile time).
/// - **No unwinding**: `$handler` must never panic/unwind across the naked ISR
///   boundary; unwinding out of an interrupt trampoline is immediate undefined
///   behavior.
/// - **TriCore CSA setup**: The Context Save Area free list (`FCX`/`LCX`) must
///   be initialized with enough free CSAs for the hardware upper-context save,
///   `svlcx`, and any nested calls inside `$handler`, and `BIV`/`BTV` must be
///   properly configured before interrupts/traps are enabled.
/// - **Entry contract**: The generated symbol must only be entered via hardware
///   interrupt or trap vectoring, never called as an ordinary function.
#[deprecated(
    note = "use `pub unsafe extern \"tricore-interrupt\" fn` or `extern \"tricore-interrupt-trap\" fn` directly to avoid the extra 64-byte CSA frame"
)]
#[macro_export]
macro_rules! tricore_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        const _: extern "C" fn() = $handler;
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
///
/// # Deprecation
/// Prefer a native `pub unsafe extern "tricore-interrupt-hv" fn ...()`
/// function instead of this naked trampoline macro. Native hypervisor
/// interrupt ABIs emit `svlcx`, `rslcx`, and `rfh` (when `+hv` is enabled)
/// directly without allocating an extra 64-byte CSA frame for a nested `call`.
///
/// # Safety
/// - **Handler ABI**: `$handler` must have the exact `extern "C" fn()` signature
///   (enforced at compile time).
/// - **No unwinding**: `$handler` must never panic/unwind across the naked ISR
///   boundary; unwinding out of a hypervisor trampoline is immediate undefined
///   behavior.
/// - **TriCore CSA & hypervisor setup**: Requires TC1.8 virtualization (`+hv`)
///   in hypervisor mode (`rfh`). The Context Save Area free list (`FCX`/`LCX`)
///   must have sufficient free CSAs for the hardware upper-context save,
///   `svlcx`, and any nested calls inside `$handler`, and `BHV` must be
///   configured before hypervisor traps/interrupts are enabled.
/// - **Entry contract**: The generated symbol must only be entered via TC1.8
///   hypervisor vectoring, never called as an ordinary function.
#[deprecated(
    note = "use `pub unsafe extern \"tricore-interrupt-hv\" fn` directly to avoid the extra 64-byte CSA frame"
)]
#[macro_export]
macro_rules! tricore_hv_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        const _: extern "C" fn() = $handler;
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
