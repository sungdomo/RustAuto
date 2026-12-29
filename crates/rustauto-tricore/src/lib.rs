#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Low-level `#![no_std]` HAL for Infineon TriCore TC1.6.2 / TC1.8 (AURIX TC3xx / TC4xx).
//!
//! CSFR addresses verified against Infineon TriCore TC1.8 Architecture Manual
//! Volume 1, Section 15, Table 31 (V1.0.0, 2024-02-14).

pub mod asclin;
pub mod bringup;
pub mod clock;
pub mod endinit;
pub mod gpio;
pub mod ir;
pub mod mcmcan;
pub mod smp;
pub mod stm;
pub mod watchdog;

/// Named Core Special Function Register (CSFR) offsets for `mfcr` / `mtcr` / `mfdcr` / `mtdcr`.
pub mod csfr {
    // Core control & context
    /// Previous Context Information register (`0xFE00`).
    pub const PCXI: u16 = 0xFE00;
    /// Program Status Word (`0xFE04`).
    pub const PSW: u16 = 0xFE04;
    /// Program Counter (`0xFE08`).
    pub const PC: u16 = 0xFE08;
    /// Core Configuration Register (`0xFE14`).
    pub const CORECON: u16 = 0xFE14;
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
