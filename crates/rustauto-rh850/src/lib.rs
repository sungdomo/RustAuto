#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Low-level `#![no_std]` HAL for Renesas RH850G3M / RH850G4MH / RH850/U2B.
//!
//! Provides zero-overhead wrappers over system register access (`stsr`/`ldsr`
//! and single-descriptor [`read_sr`]/[`write_sr`]), interrupt save/restore
//! ([`disable_and_save`]/[`restore`]), barriers, named cache/prefetch helpers,
//! FXU control ([`fxu`]), PMU timestamping, virtualization/GSR block transfer,
//! traps, and EI/FE/banked ISR trampolines.

/// `PSW.ID` (bit 5): EI-level interrupt disable flag (`1` = disabled, `0` = enabled).
pub const PSW_ID_MASK: u32 = 1 << 5;

/// Pack an RH850 `(regID, selID)` system register pair into a single `u16`
/// descriptor (`(selID << 8) | regID`) for [`read_sr`] and [`write_sr`].
///
/// # Panics
/// Panics at compile time (when evaluated in a `const` context) or runtime if
/// `reg.0 >= 32` or `reg.1 >= 32`.
#[inline(always)]
pub const fn pack_sr(reg: (u8, u8)) -> u16 {
    assert!(reg.0 < 32, "REG_ID must be in 0..31");
    assert!(reg.1 < 32, "SEL_ID must be in 0..31");
    ((reg.1 as u16) << 8) | (reg.0 as u16)
}

/// Named `(regID, selID)` constants for RH850 system registers.
///
/// For single-argument access via [`read_sr`] and [`write_sr`], use the packed
/// `u16` constants in [`sr::id`] or pass any tuple through [`pack_sr`].
pub mod sr {
    /// Exception-level interrupt PC (`SR0, 0`).
    pub const EIPC: (u8, u8) = (0, 0);
    /// Exception-level interrupt PSW (`SR1, 0`).
    pub const EIPSW: (u8, u8) = (1, 0);
    /// FE-level exception PC (`SR2, 0`).
    pub const FEPC: (u8, u8) = (2, 0);
    /// FE-level exception PSW (`SR3, 0`).
    pub const FEPSW: (u8, u8) = (3, 0);
    /// Program Status Word (`SR5, 0`).
    pub const PSW: (u8, u8) = (5, 0);
    /// Floating-Point Configuration/Status Register (`SR6, 0`).
    pub const FPSR: (u8, u8) = (6, 0);
    /// Floating-Point Exception Program Counter (`SR7, 0`).
    pub const FPEPC: (u8, u8) = (7, 0);
    /// Floating-Point Operation Status Register (`SR8, 0`).
    pub const FPST: (u8, u8) = (8, 0);
    /// Floating-Point Comparison Result Register (`SR9, 0`).
    pub const FPCC: (u8, u8) = (9, 0);
    /// EI-level exception cause register (`SR13, 0`).
    pub const EIIC: (u8, u8) = (13, 0);
    /// FE-level exception cause register (`SR14, 0`).
    pub const FEIC: (u8, u8) = (14, 0);
    /// CALLT execution status PC (`SR16, 0`).
    pub const CTPC: (u8, u8) = (16, 0);
    /// CALLT execution status PSW (`SR17, 0`).
    pub const CTPSW: (u8, u8) = (17, 0);
    /// CALLT base pointer (`SR20, 0`).
    pub const CTBP: (u8, u8) = (20, 0);
    /// EI-level working register (`SR28, 0`).
    pub const EIWR: (u8, u8) = (28, 0);
    /// FE-level working register (`SR29, 0`).
    pub const FEWR: (u8, u8) = (29, 0);

    /// Exception handler vector base address (`SR3, 1`).
    pub const EBASE: (u8, u8) = (3, 1);
    /// Interrupt handler table base pointer (`SR4, 1`).
    pub const INTBP: (u8, u8) = (4, 1);
    /// Processor ID register (`SR6, 1`).
    pub const PID: (u8, u8) = (6, 1);
    /// SYSCALL operation setting register (`SR11, 1`).
    pub const SCCFG: (u8, u8) = (11, 1);
    /// SYSCALL base pointer (`SR12, 1`).
    pub const SCBP: (u8, u8) = (12, 1);
    /// CPU control register (`SR13, 1`).
    pub const MCTL: (u8, u8) = (13, 1);

    /// Processor Element ID (`SR0, 2`).
    pub const PEID: (u8, u8) = (0, 2);
    /// Bus Master ID (`SR1, 2`).
    pub const BMID: (u8, u8) = (1, 2);
    /// Memory Error Address (`SR6, 2`).
    pub const MEA: (u8, u8) = (6, 2);
    /// Memory Error Information (`SR8, 2`).
    pub const MEI: (u8, u8) = (8, 2);
    /// Register Bank Base Pointer (`SR18, 2`).
    pub const RBIP: (u8, u8) = (18, 2);

    // G4MH Virtualization (RH850G4MH Virtualization HW UM)
    /// Host/Guest Program Status Word (`SR15, 0`).
    pub const PSWH: (u8, u8) = (15, 0);
    /// EI-level Host/Guest PSW (`SR18, 0`).
    pub const EIPSWH: (u8, u8) = (18, 0);
    /// FE-level Host/Guest PSW (`SR19, 0`).
    pub const FEPSWH: (u8, u8) = (19, 0);
    /// Hypervisor Configuration Register (`SR16, 1`).
    pub const HVCFG: (u8, u8) = (16, 1);
    /// Guest Mode Configuration Register (`SR17, 1`).
    pub const GMCFG: (u8, u8) = (17, 1);
    /// Hypervisor Software Base (`SR20, 1`).
    pub const HVSB: (u8, u8) = (20, 1);
    /// Guest Mode Program Status Word (`SR5, 9`).
    pub const GMPSW: (u8, u8) = (5, 9);
    /// Guest Mode Exception Base Address (`SR19, 9`).
    pub const GMEBASE: (u8, u8) = (19, 9);
    /// Guest Mode Processor Element ID (`SR30, 9`).
    pub const GMPEID: (u8, u8) = (30, 9);

    // FXU extended floating-point control/status (RH850/U2B HW UM)
    /// FXU Floating-Point Configuration/Status Register (`SR6, 10`).
    pub const FXSR: (u8, u8) = (6, 10);

    // PMU 64-bit timestamp counter (RH850/U2B HW UM)
    /// PMU 64-bit timestamp counter low 32 bits (`SR0, 11`).
    pub const TSCOUNTL: (u8, u8) = (0, 11);
    /// PMU 64-bit timestamp counter high 32 bits (`SR1, 11`).
    pub const TSCOUNTH: (u8, u8) = (1, 11);
    /// PMU timestamp counter control register (`SR2, 11`).
    pub const TSCTRL: (u8, u8) = (2, 11);

    /// Packed `u16` system register descriptors (`(selID << 8) | regID`) for
    /// single-argument [`read_sr`](crate::read_sr) and [`write_sr`](crate::write_sr).
    pub mod id {
        use crate::pack_sr;

        /// Packed descriptor for [`super::EIPC`].
        pub const EIPC: u16 = pack_sr(super::EIPC);
        /// Packed descriptor for [`super::EIPSW`].
        pub const EIPSW: u16 = pack_sr(super::EIPSW);
        /// Packed descriptor for [`super::FEPC`].
        pub const FEPC: u16 = pack_sr(super::FEPC);
        /// Packed descriptor for [`super::FEPSW`].
        pub const FEPSW: u16 = pack_sr(super::FEPSW);
        /// Packed descriptor for [`super::PSW`].
        pub const PSW: u16 = pack_sr(super::PSW);
        /// Packed descriptor for [`super::FPSR`].
        pub const FPSR: u16 = pack_sr(super::FPSR);
        /// Packed descriptor for [`super::FPEPC`].
        pub const FPEPC: u16 = pack_sr(super::FPEPC);
        /// Packed descriptor for [`super::FPST`].
        pub const FPST: u16 = pack_sr(super::FPST);
        /// Packed descriptor for [`super::FPCC`].
        pub const FPCC: u16 = pack_sr(super::FPCC);
        /// Packed descriptor for [`super::EIIC`].
        pub const EIIC: u16 = pack_sr(super::EIIC);
        /// Packed descriptor for [`super::FEIC`].
        pub const FEIC: u16 = pack_sr(super::FEIC);
        /// Packed descriptor for [`super::CTPC`].
        pub const CTPC: u16 = pack_sr(super::CTPC);
        /// Packed descriptor for [`super::CTPSW`].
        pub const CTPSW: u16 = pack_sr(super::CTPSW);
        /// Packed descriptor for [`super::CTBP`].
        pub const CTBP: u16 = pack_sr(super::CTBP);
        /// Packed descriptor for [`super::EIWR`].
        pub const EIWR: u16 = pack_sr(super::EIWR);
        /// Packed descriptor for [`super::FEWR`].
        pub const FEWR: u16 = pack_sr(super::FEWR);

        /// Packed descriptor for [`super::EBASE`].
        pub const EBASE: u16 = pack_sr(super::EBASE);
        /// Packed descriptor for [`super::INTBP`].
        pub const INTBP: u16 = pack_sr(super::INTBP);
        /// Packed descriptor for [`super::PID`].
        pub const PID: u16 = pack_sr(super::PID);
        /// Packed descriptor for [`super::SCCFG`].
        pub const SCCFG: u16 = pack_sr(super::SCCFG);
        /// Packed descriptor for [`super::SCBP`].
        pub const SCBP: u16 = pack_sr(super::SCBP);
        /// Packed descriptor for [`super::MCTL`].
        pub const MCTL: u16 = pack_sr(super::MCTL);

        /// Packed descriptor for [`super::PEID`].
        pub const PEID: u16 = pack_sr(super::PEID);
        /// Packed descriptor for [`super::BMID`].
        pub const BMID: u16 = pack_sr(super::BMID);
        /// Packed descriptor for [`super::MEA`].
        pub const MEA: u16 = pack_sr(super::MEA);
        /// Packed descriptor for [`super::MEI`].
        pub const MEI: u16 = pack_sr(super::MEI);
        /// Packed descriptor for [`super::RBIP`].
        pub const RBIP: u16 = pack_sr(super::RBIP);

        /// Packed descriptor for [`super::PSWH`].
        pub const PSWH: u16 = pack_sr(super::PSWH);
        /// Packed descriptor for [`super::EIPSWH`].
        pub const EIPSWH: u16 = pack_sr(super::EIPSWH);
        /// Packed descriptor for [`super::FEPSWH`].
        pub const FEPSWH: u16 = pack_sr(super::FEPSWH);
        /// Packed descriptor for [`super::HVCFG`].
        pub const HVCFG: u16 = pack_sr(super::HVCFG);
        /// Packed descriptor for [`super::GMCFG`].
        pub const GMCFG: u16 = pack_sr(super::GMCFG);
        /// Packed descriptor for [`super::HVSB`].
        pub const HVSB: u16 = pack_sr(super::HVSB);
        /// Packed descriptor for [`super::GMPSW`].
        pub const GMPSW: u16 = pack_sr(super::GMPSW);
        /// Packed descriptor for [`super::GMEBASE`].
        pub const GMEBASE: u16 = pack_sr(super::GMEBASE);
        /// Packed descriptor for [`super::GMPEID`].
        pub const GMPEID: u16 = pack_sr(super::GMPEID);

        /// Packed descriptor for [`super::FXSR`].
        pub const FXSR: u16 = pack_sr(super::FXSR);

        /// Packed descriptor for [`super::TSCOUNTL`].
        pub const TSCOUNTL: u16 = pack_sr(super::TSCOUNTL);
        /// Packed descriptor for [`super::TSCOUNTH`].
        pub const TSCOUNTH: u16 = pack_sr(super::TSCOUNTH);
        /// Packed descriptor for [`super::TSCTRL`].
        pub const TSCTRL: u16 = pack_sr(super::TSCTRL);
    }
}

/// Named 7-bit `cacheop` opcodes for the RH850G3M / RH850G4MH `CACHE` instruction.
///
/// Verified against Renesas RH850G3M / RH850G4MH Software User's Manual
/// (`CACHE cacheop, [reg1]`).
pub mod cache_op {
    /// `CHBII` (`0x00`): Instruction cache hit-based block invalidate.
    pub const CHBII: u8 = 0x00;
    /// `CIBII` (`0x20`): Instruction cache index-based block invalidate.
    pub const CIBII: u8 = 0x20;
    /// `CFALI` (`0x40`): Instruction cache fetch and lock.
    pub const CFALI: u8 = 0x40;
    /// `CISTI` (`0x60`): Instruction cache index-based tag store.
    pub const CISTI: u8 = 0x60;
    /// `CILDI` (`0x61`): Instruction cache index-based tag load.
    pub const CILDI: u8 = 0x61;
}

/// Named 5-bit `prefop` opcodes for the RH850G3M / RH850G4MH `PREF` instruction.
///
/// Verified against Renesas RH850G3M / RH850G4MH Software User's Manual
/// (`PREF prefop, [reg1]`).
pub mod pref_op {
    /// `PREFI` (`0x00`): Prefetch instruction cache line.
    pub const PREFI: u8 = 0x00;
}

/// Minimal RH850G4MH / RH850/U2B FXU (128-bit FP-SIMD coprocessor) control and
/// status wrappers.
///
/// FXU execution requires `PSW.CU1` (bit 17) to be set in supervisor mode.
pub mod fxu {
    use crate::{read_sr, sr, syncp, write_sr};

    /// `PSW.CU1` (bit 17): FXU coprocessor enable bit.
    pub const PSW_CU1_MASK: u32 = 1 << 17;

    /// Enable the FXU coprocessor by setting `PSW.CU1` (bit 17) and issuing `syncp`.
    ///
    /// # Safety
    /// Modifies `PSW`, which requires supervisor privilege and affects core
    /// coprocessor availability.
    #[inline(always)]
    pub unsafe fn enable() {
        unsafe {
            let psw = read_sr::<{ sr::id::PSW }>();
            write_sr::<{ sr::id::PSW }>(psw | PSW_CU1_MASK);
            syncp();
        }
    }

    /// Disable the FXU coprocessor by clearing `PSW.CU1` (bit 17) and issuing `syncp`.
    ///
    /// # Safety
    /// Modifies `PSW`, which requires supervisor privilege. Subsequent FXU
    /// instructions will raise a coprocessor unusable (`UCPOP`) exception.
    #[inline(always)]
    pub unsafe fn disable() {
        unsafe {
            let psw = read_sr::<{ sr::id::PSW }>();
            write_sr::<{ sr::id::PSW }>(psw & !PSW_CU1_MASK);
            syncp();
        }
    }

    /// Return `true` if `PSW.CU1` (FXU coprocessor enable) is currently set.
    ///
    /// # Safety
    /// Reads `PSW` via `stsr 5, dst, 0`.
    #[inline(always)]
    pub unsafe fn is_enabled() -> bool {
        (unsafe { read_sr::<{ sr::id::PSW }>() } & PSW_CU1_MASK) != 0
    }

    /// Read the FXU Configuration/Status Register (`FXSR`, `SR6, 10`).
    ///
    /// # Safety
    /// Requires an RH850G4MH/U2B core with FXU present and `PSW.CU1 == 1`;
    /// otherwise raises a coprocessor unusable (`UCPOP`) or reserved
    /// instruction exception.
    #[inline(always)]
    pub unsafe fn read_fxsr() -> u32 {
        unsafe { read_sr::<{ sr::id::FXSR }>() }
    }

    /// Write the FXU Configuration/Status Register (`FXSR`, `SR6, 10`).
    ///
    /// # Safety
    /// Requires an RH850G4MH/U2B core with FXU present and `PSW.CU1 == 1`.
    /// Alters FXU rounding mode, subnormal handling, and sticky/exception flags.
    #[inline(always)]
    pub unsafe fn write_fxsr(val: u32) {
        unsafe { write_sr::<{ sr::id::FXSR }>(val) }
    }
}

/// Enable and optionally reset the 64-bit PMU timestamp counter (`TSCTRL.CEN = 1`).
///
/// # Safety
/// Writes supervisor-only timestamp control registers (`TSCOUNTL`/`TSCOUNTH`/`TSCTRL`).
#[inline(always)]
pub unsafe fn enable_tscount(reset: bool) {
    unsafe {
        if reset {
            write_sr::<{ sr::id::TSCTRL }>(0);
            write_sr::<{ sr::id::TSCOUNTL }>(0);
            write_sr::<{ sr::id::TSCOUNTH }>(0);
        }
        write_sr::<{ sr::id::TSCTRL }>(1);
        syncp();
    }
}

/// Read the 64-bit PMU timestamp counter (`TSCOUNTH:TSCOUNTL`) coherently.
#[inline(always)]
pub fn read_tscount64() -> u64 {
    loop {
        // SAFETY: TSCOUNTL/TSCOUNTH are readable in UM and SV modes per U2B HW UM.
        let hi1 = unsafe { read_sr::<{ sr::id::TSCOUNTH }>() };
        let lo = unsafe { read_sr::<{ sr::id::TSCOUNTL }>() };
        let hi2 = unsafe { read_sr::<{ sr::id::TSCOUNTH }>() };
        if hi1 == hi2 {
            return ((hi1 as u64) << 32) | (lo as u64);
        }
    }
}

/// Read an RH850 system register via `stsr regID, dst, selID`.
///
/// # Safety
/// Reading privileged/processor-specific system registers may trap outside supervisor mode.
#[inline(always)]
pub unsafe fn stsr<const REG_ID: u8, const SEL_ID: u8>() -> u32 {
    const {
        assert!(REG_ID < 32, "REG_ID must be in 0..31");
        assert!(SEL_ID < 32, "SEL_ID must be in 0..31");
    }
    let val: u32;
    unsafe {
        core::arch::asm!(
            "stsr {reg_id}, {dst}, {sel_id}",
            reg_id = const REG_ID,
            dst = out(reg) val,
            sel_id = const SEL_ID,
            options(nostack, preserves_flags),
        );
    }
    val
}

/// Write an RH850 system register via `ldsr src, regID, selID`.
///
/// # Safety
/// Writing system control registers changes core execution, FPU, MPU, or interrupt state.
#[inline(always)]
pub unsafe fn ldsr<const REG_ID: u8, const SEL_ID: u8>(val: u32) {
    const {
        assert!(REG_ID < 32, "REG_ID must be in 0..31");
        assert!(SEL_ID < 32, "SEL_ID must be in 0..31");
    }
    unsafe {
        core::arch::asm!(
            "ldsr {src}, {reg_id}, {sel_id}",
            src = in(reg) val,
            reg_id = const REG_ID,
            sel_id = const SEL_ID,
            options(nostack, preserves_flags),
        );
    }
}

/// Read an RH850 system register using a packed `u16` descriptor from [`sr::id`]
/// or [`pack_sr`].
///
/// Emits the same single `stsr regID, dst, selID` instruction as [`stsr`].
///
/// # Safety
/// Reading privileged/processor-specific system registers may trap outside supervisor mode.
#[inline(always)]
pub unsafe fn read_sr<const REG: u16>() -> u32 {
    const {
        assert!((REG & 0xFF) < 32, "REG_ID must be in 0..31");
        assert!((REG >> 8) < 32, "SEL_ID must be in 0..31");
    }
    let val: u32;
    unsafe {
        core::arch::asm!(
            "stsr {reg_id}, {dst}, {sel_id}",
            reg_id = const (REG & 0xFF) as u8,
            dst = out(reg) val,
            sel_id = const (REG >> 8) as u8,
            options(nostack, preserves_flags),
        );
    }
    val
}

/// Write an RH850 system register using a packed `u16` descriptor from [`sr::id`]
/// or [`pack_sr`].
///
/// Emits the same single `ldsr src, regID, selID` instruction as [`ldsr`].
///
/// # Safety
/// Writing system control registers changes core execution, FPU, MPU, or interrupt state.
#[inline(always)]
pub unsafe fn write_sr<const REG: u16>(val: u32) {
    const {
        assert!(REG & 0xFF < 32, "REG_ID must be in 0..31");
        assert!((REG >> 8) < 32, "SEL_ID must be in 0..31");
    }
    unsafe {
        core::arch::asm!(
            "ldsr {src}, {reg_id}, {sel_id}",
            src = in(reg) val,
            reg_id = const (REG & 0xFF) as u8,
            sel_id = const (REG >> 8) as u8,
            options(nostack, preserves_flags),
        );
    }
}

/// Synchronize memory accesses (`syncm`).
#[inline(always)]
pub fn syncm() {
    unsafe { core::arch::asm!("syncm", options(nostack, preserves_flags)) }
}

/// Synchronize the instruction pipeline (`syncp`).
#[inline(always)]
pub fn syncp() {
    unsafe { core::arch::asm!("syncp", options(nostack, preserves_flags)) }
}

/// Synchronize the instruction pipeline and instruction fetch (`synci`).
#[inline(always)]
pub fn synci() {
    unsafe { core::arch::asm!("synci", options(nostack, preserves_flags)) }
}

/// Synchronize pending exceptions (`synce`).
#[inline(always)]
pub fn synce() {
    unsafe { core::arch::asm!("synce", options(nostack, preserves_flags)) }
}

/// Disable EI-level maskable interrupts (`di`, sets `PSW.ID = 1`).
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`); masking interrupts can delay
/// real-time fault or watchdog handlers if held too long.
#[inline(always)]
pub unsafe fn di() {
    unsafe { core::arch::asm!("di", options(nostack, preserves_flags)) }
}

/// Enable EI-level maskable interrupts (`ei`, clears `PSW.ID = 0`).
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Enabling interrupts may
/// immediately vector to pending ISRs, so interrupt tables and critical
/// sections must be properly initialized.
#[inline(always)]
pub unsafe fn ei() {
    unsafe { core::arch::asm!("ei", options(nostack, preserves_flags)) }
}

/// Disable EI-level maskable interrupts (portable alias for [`di`]).
///
/// # Safety
/// Same requirements as [`di`].
#[inline(always)]
pub unsafe fn disable() {
    unsafe { di() }
}

/// Enable EI-level maskable interrupts (portable alias for [`ei`]).
///
/// # Safety
/// Same requirements as [`ei`].
#[inline(always)]
pub unsafe fn enable() {
    unsafe { ei() }
}

/// Save the previous `PSW` (including `PSW.ID`, bit 5) and disable EI-level
/// interrupts (`stsr 5, dst, 0` + `di`).
///
/// Pass the returned value to [`restore`] to restore the prior interrupt enable
/// state.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`) to execute `di`.
#[inline(always)]
pub unsafe fn disable_and_save() -> u32 {
    let prev: u32;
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

/// Restore the previous EI-level interrupt enable state returned by
/// [`disable_and_save`].
///
/// Assumes interrupts are currently disabled (as paired with
/// [`disable_and_save`]) and re-enables them via `ei` if `PSW.ID`
/// ([`PSW_ID_MASK`]) was clear (`0`) in `prev`. Issues a
/// [`core::sync::atomic::compiler_fence`] with `Ordering::Release`
/// unconditionally so nested critical sections preserve compiler memory
/// ordering even when `PSW.ID` was already set and `ei` is skipped.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). `prev` must be a `PSW` value
/// previously returned by [`disable_and_save`]. Re-enabling interrupts may
/// immediately trigger pending ISRs.
#[inline(always)]
pub unsafe fn restore(prev: u32) {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Release);
    if (prev & PSW_ID_MASK) == 0 {
        unsafe { ei() };
    }
}

/// Scoped RAII critical-section guard that masks EI-level interrupts on entry
/// and restores the prior interrupt enable state (`PSW.ID`) on drop.
///
/// Dropping this guard invokes [`restore`] with the saved `PSW` captured by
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
    /// Enter a critical section by saving the current `PSW` and disabling
    /// EI-level interrupts via [`disable_and_save`].
    ///
    /// Interrupts are restored automatically when the returned guard is dropped.
    ///
    /// # Safety
    /// Requires supervisor privilege (`PSW.UM == 0`). Masking interrupts for
    /// extended periods can delay fault or watchdog servicing, and dropping the
    /// guard may immediately vector to pending ISRs if interrupts were
    /// previously enabled.
    #[inline(always)]
    pub unsafe fn enter() -> Self {
        let saved = unsafe { disable_and_save() };
        Self {
            saved,
            _not_send: core::marker::PhantomData,
        }
    }

    /// Return the raw `PSW` value captured when entering this critical section.
    #[inline(always)]
    pub const fn saved_state(&self) -> u32 {
        self.saved
    }
}

impl Drop for CriticalSection {
    #[inline(always)]
    fn drop(&mut self) {
        // SAFETY: `self.saved` was captured by `disable_and_save` in
        // `CriticalSection::enter`, where the caller upheld the supervisor
        // privilege requirements for interrupt masking and restoration.
        unsafe { restore(self.saved) };
    }
}

/// Execute closure `f` with EI-level interrupts masked, restoring the prior
/// interrupt enable state (`PSW.ID`) when `f` returns or unwinds.
///
/// This is a scoped convenience wrapper around [`CriticalSection::enter`] that
/// guarantees [`restore`] runs on normal exits, early returns, and unwinding
/// panics.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Masking interrupts for
/// extended periods can delay fault or watchdog servicing, and restoring the
/// prior state on exit may immediately vector to pending ISRs.
#[inline(always)]
pub unsafe fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    let _guard = unsafe { CriticalSection::enter() };
    f()
}

/// Execute a no-operation instruction (`nop`).
#[inline(always)]
pub fn nop() {
    unsafe { core::arch::asm!("nop", options(nomem, nostack, preserves_flags)) }
}

/// Stop CPU execution until an interrupt or reset occurs (`halt`).
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`); calling `halt` with
/// interrupts masked will stall the core indefinitely.
#[inline(always)]
pub unsafe fn halt() {
    unsafe { core::arch::asm!("halt", options(nostack, preserves_flags)) }
}

/// Enter low-power wait-for-interrupt state (portable alias for [`halt`]).
///
/// # Safety
/// Same requirements as [`halt`].
#[inline(always)]
pub unsafe fn wait() {
    unsafe { halt() }
}

/// Temporarily pause instruction issue to reduce power/bus contention (`snooze`).
///
/// # Safety
/// May require supervisor privilege depending on core configuration (`MCTL`),
/// and introduces a hardware-defined execution pause.
#[inline(always)]
pub unsafe fn snooze() {
    unsafe { core::arch::asm!("snooze", options(nostack, preserves_flags)) }
}

/// Clear the processor's LL/SC load-link reservation (`cll`).
#[inline(always)]
pub fn cll() {
    unsafe { core::arch::asm!("cll", options(nostack, preserves_flags)) }
}

/// Trigger a software `TRAP0` exception (`trap 0`).
///
/// # Safety
/// Transfers control to the `TRAP0` exception vector; `EBASE` and the trap
/// exception handler must be configured and adhere to the caller's register
/// and stack contract.
#[inline(always)]
pub unsafe fn trap0() {
    unsafe { core::arch::asm!("trap 0") }
}

/// Intentionally trigger a Reserved Instruction Exception (`rie`).
///
/// # Safety
/// Unconditionally raises a synchronous `RIE` exception; `EBASE` and the `RIE`
/// exception handler must be configured to handle it safely.
#[inline(always)]
pub unsafe fn rie() {
    unsafe { core::arch::asm!("rie") }
}

/// Trigger an FE-level software trap (`fetrap vec`, `1..=15`).
///
/// # Safety
/// Transfers control to the FE-level trap vector; the vector table and FE
/// exception handler must be configured and safe to execute.
#[inline(always)]
pub unsafe fn fetrap<const VEC: u8>() {
    const {
        assert!(VEC >= 1 && VEC <= 15, "fetrap vector must be in 1..15");
    }
    unsafe {
        core::arch::asm!(
            "fetrap {vec}",
            vec = const VEC,
            options(nostack, preserves_flags),
        );
    }
}

/// Invoke a `CALLT` table entry (`callt idx`, `0..=63`).
///
/// # Safety
/// `CTBP` must point to a valid `CALLT` table with an initialized handler for
/// `IDX`, and the handler must adhere to the caller's register/stack contract.
#[inline(always)]
pub unsafe fn callt<const IDX: u8>() {
    const {
        assert!(IDX < 64, "callt table index must be in 0..63");
    }
    unsafe {
        core::arch::asm!(
            "callt {idx}",
            idx = const IDX,
            options(nostack),
        );
    }
}

/// Invoke a `SYSCALL` vector (`syscall vec`, `0..=255`).
///
/// # Safety
/// `SCBP` and `SCCFG` must be configured with a valid handler for `VEC` that
/// obeys the caller's ABI and privilege transition contract.
#[inline(always)]
pub unsafe fn syscall<const VEC: u8>() {
    unsafe {
        core::arch::asm!(
            "syscall {vec}",
            vec = const VEC,
            options(nostack),
        );
    }
}

/// Execute an RH850 `cache OP, [addr]` maintenance operation (`0..=127`).
///
/// Prefer the named constants in [`cache_op`] or the named wrappers
/// ([`cache_chbii`], [`cache_cibii`], [`cache_cfali`], [`cache_cisti`],
/// [`cache_cildi`]) over raw numeric literals.
///
/// # Safety
/// `OP` must be a valid cache opcode for the target RH850 core, `addr` must be
/// a valid address or cache index for `OP`, and privileged cache maintenance
/// operations require supervisor mode.
#[inline(always)]
pub unsafe fn cache<const OP: u8>(addr: *const u8) {
    const {
        assert!(OP < 128, "cacheop must be in 0..127");
    }
    unsafe {
        core::arch::asm!(
            "cache {op}, [{addr}]",
            op = const OP,
            addr = in(reg) addr,
            options(nostack, preserves_flags),
        );
    }
}

/// Instruction cache hit-based block invalidate (`cache 0x00, [addr]` / `CHBII`).
///
/// # Safety
/// `addr` must point to a valid instruction memory address for the target core;
/// requires supervisor privilege when cache maintenance is restricted.
#[inline(always)]
pub unsafe fn cache_chbii(addr: *const u8) {
    unsafe { cache::<{ cache_op::CHBII }>(addr) }
}

/// Instruction cache index-based block invalidate (`cache 0x20, [addr]` / `CIBII`).
///
/// # Safety
/// `addr` must encode a valid instruction cache way/index for the target core;
/// requires supervisor privilege.
#[inline(always)]
pub unsafe fn cache_cibii(addr: *const u8) {
    unsafe { cache::<{ cache_op::CIBII }>(addr) }
}

/// Instruction cache fetch and lock (`cache 0x40, [addr]` / `CFALI`).
///
/// # Safety
/// `addr` must point to a valid cacheable instruction address; requires
/// supervisor privilege and sufficient unlocked cache ways.
#[inline(always)]
pub unsafe fn cache_cfali(addr: *const u8) {
    unsafe { cache::<{ cache_op::CFALI }>(addr) }
}

/// Instruction cache index-based tag store (`cache 0x60, [addr]` / `CISTI`).
///
/// # Safety
/// `addr` must encode a valid instruction cache way/index; requires supervisor
/// privilege and properly initialized cache tag system registers (`ICTAGL`/`ICTAGH`).
#[inline(always)]
pub unsafe fn cache_cisti(addr: *const u8) {
    unsafe { cache::<{ cache_op::CISTI }>(addr) }
}

/// Instruction cache index-based tag load (`cache 0x61, [addr]` / `CILDI`).
///
/// # Safety
/// `addr` must encode a valid instruction cache way/index; requires supervisor
/// privilege and overwrites cache tag system registers (`ICTAGL`/`ICTAGH`).
#[inline(always)]
pub unsafe fn cache_cildi(addr: *const u8) {
    unsafe { cache::<{ cache_op::CILDI }>(addr) }
}

/// Execute an RH850 `pref OP, [addr]` prefetch operation (`0..=31`).
///
/// Prefer [`pref_op::PREFI`] or [`pref_i`] over raw numeric literals.
///
/// # Safety
/// `OP` must be a valid prefetch opcode for the target RH850 core and `addr`
/// must not violate memory protection or device-memory side-effect constraints.
#[inline(always)]
pub unsafe fn pref<const OP: u8>(addr: *const u8) {
    const {
        assert!(OP < 32, "prefop must be in 0..31");
    }
    unsafe {
        core::arch::asm!(
            "pref {op}, [{addr}]",
            op = const OP,
            addr = in(reg) addr,
            options(nostack, preserves_flags),
        );
    }
}

/// Prefetch an instruction cache line (`pref 0x00, [addr]` / `PREFI`).
///
/// # Safety
/// `addr` must be a valid instruction memory address that does not trigger
/// unwanted side effects or bus faults when prefetched.
#[inline(always)]
pub unsafe fn pref_i(addr: *const u8) {
    unsafe { pref::<{ pref_op::PREFI }>(addr) }
}

/// Trigger an RH850G4MH hypervisor trap (`hvtrap vec`, `0..=31`).
///
/// # Safety
/// Requires virtualization support (`+hv`, `HVCFG.HVE == 1`) and a configured
/// hypervisor trap handler at `EBASE + 0x020`.
#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn hvtrap<const VEC: u8>() {
    const {
        assert!(VEC < 32, "hvtrap vector must be in 0..31");
    }
    unsafe {
        core::arch::asm!(
            "hvtrap {vec}",
            vec = const VEC,
            options(nostack),
        );
    }
}

/// Load Guest System Registers (GSR) from memory (`ldm.gsr [buf]`).
///
/// # Safety
/// - **Privilege**: Must execute in Host Mode with Supervisor privilege
///   (`+hv`, `HVCFG.HVE == 1`, `PSWH.GM == 0`, `PSW.UM == 0`); otherwise
///   triggers a privilege (`PIE`) or reserved instruction (`RIE`) exception.
/// - **Alignment**: `buf` must be 4-byte aligned.
/// - **Buffer size & validity**: `buf` must point to a valid, readable memory
///   region large enough to hold the entire RH850G4MH GSR context save block
///   (32 `u32` words / 128 bytes per the RH850G4MH Virtualization Hardware
///   Manual), with no concurrent mutation during the transfer.
#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn ldm_gsr(buf: *const u32) {
    unsafe {
        core::arch::asm!(
            "ldm.gsr [{buf}]",
            buf = in(reg) buf,
            options(nostack, preserves_flags),
        );
    }
}

/// Store Guest System Registers (GSR) to memory (`stm.gsr [buf]`).
///
/// # Safety
/// - **Privilege**: Must execute in Host Mode with Supervisor privilege
///   (`+hv`, `HVCFG.HVE == 1`, `PSWH.GM == 0`, `PSW.UM == 0`); otherwise
///   triggers a privilege (`PIE`) or reserved instruction (`RIE`) exception.
/// - **Alignment**: `buf` must be 4-byte aligned.
/// - **Buffer size & validity**: `buf` must point to a valid, writable,
///   exclusively accessible memory region large enough to hold the entire
///   RH850G4MH GSR context save block (32 `u32` words / 128 bytes per the
///   RH850G4MH Virtualization Hardware Manual).
#[cfg(target_feature = "hv")]
#[inline(always)]
pub unsafe fn stm_gsr(buf: *mut u32) {
    unsafe {
        core::arch::asm!(
            "stm.gsr [{buf}]",
            buf = in(reg) buf,
            options(nostack, preserves_flags),
        );
    }
}

/// Swap bytes within a 32-bit word (`bsw src, dst`, reversing byte order across all 4 bytes).
#[inline(always)]
pub fn bsw(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "bsw {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Swap bytes within each 16-bit halfword of a 32-bit word (`bsh src, dst`).
#[inline(always)]
pub fn bsh(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "bsh {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Swap the upper and lower 16-bit halfwords of a 32-bit word (`hsw src, dst`).
#[inline(always)]
pub fn hsw(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "hsw {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Copy a 32-bit word while updating `PSW` halfword zero/sign flags (`hsh src, dst`).
#[inline(always)]
pub fn hsh(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "hsh {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Search for the first `0` bit from the LSB (bit 0) toward the MSB (`sch0r src, dst`).
///
/// Returns the 1-based bit position (`1..=32`), or `0` if all bits are `1`.
#[inline(always)]
pub fn sch0r(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "sch0r {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Search for the first `1` bit from the LSB (bit 0) toward the MSB (`sch1r src, dst`).
///
/// Returns the 1-based bit position (`1..=32`), or `0` if all bits are `0`.
#[inline(always)]
pub fn sch1r(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "sch1r {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Search for the first `0` bit from the MSB (bit 31) toward the LSB (`sch0l src, dst`).
///
/// Returns the 1-based bit position from the MSB (`1..=32`), or `0` if all bits are `1`.
#[inline(always)]
pub fn sch0l(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "sch0l {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Search for the first `1` bit from the MSB (bit 31) toward the LSB (`sch1l src, dst`).
///
/// Returns the 1-based bit position from the MSB (`1..=32`), or `0` if all bits are `0`.
#[inline(always)]
pub fn sch1l(a: u32) -> u32 {
    let out: u32;
    unsafe {
        core::arch::asm!(
            "sch1l {src}, {dst}",
            src = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// 32-bit signed saturating addition (`satadd b, a, dst`, computing `a.saturating_add(b)`).
#[inline(always)]
pub fn satadd(a: i32, b: i32) -> i32 {
    let out: i32;
    unsafe {
        core::arch::asm!(
            "satadd {b}, {a}, {dst}",
            b = in(reg) b,
            a = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// 32-bit signed saturating subtraction (`satsub b, a, dst`, computing `a.saturating_sub(b)`).
#[inline(always)]
pub fn satsub(a: i32, b: i32) -> i32 {
    let out: i32;
    unsafe {
        core::arch::asm!(
            "satsub {b}, {a}, {dst}",
            b = in(reg) b,
            a = in(reg) a,
            dst = out(reg) out,
            options(pure, nomem, nostack),
        );
    }
    out
}

/// Generates an EI-level hardware interrupt trampoline (`eiret`) around an `extern "C" fn()`.
///
/// # Safety
/// - **Handler ABI**: `$handler` must have the exact `extern "C" fn()` signature
///   (enforced at compile time).
/// - **No unwinding**: `$handler` must never panic/unwind across the naked ISR
///   boundary; unwinding out of an interrupt trampoline is immediate undefined
///   behavior.
/// - **Stack & vector setup**: The active stack pointer (`r3`) must have
///   sufficient space for the saved caller-saved registers and `$handler`'s
///   frame, and `EBASE`/`INTBP` must be configured before enabling EI
///   interrupts.
/// - **Entry contract**: The generated symbol must only be entered via EI-level
///   hardware interrupt/exception vectoring, never called as an ordinary function.
#[macro_export]
macro_rules! rh850_ei_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        const _: extern "C" fn() = $handler;
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        $vis unsafe extern "C" fn $isr() {
            core::arch::naked_asm!(
                "pushsp r1-r2",
                "pushsp r6-r19",
                "pushsp r30-r31",
                "jarl {handler}, r31",
                "popsp r30-r31",
                "popsp r6-r19",
                "popsp r1-r2",
                "eiret",
                handler = sym $handler,
            );
        }
    };
}

/// Generates an FE-level hardware exception/NMI trampoline (`feret`) around an `extern "C" fn()`.
///
/// # Safety
/// - **Handler ABI**: `$handler` must have the exact `extern "C" fn()` signature
///   (enforced at compile time).
/// - **No unwinding**: `$handler` must never panic/unwind across the naked ISR
///   boundary; unwinding out of an FE exception trampoline is immediate
///   undefined behavior.
/// - **Stack & vector setup**: The active stack pointer (`r3`) must have
///   sufficient space for the saved caller-saved registers and `$handler`'s
///   frame, and `EBASE` must be configured for FE-level exceptions/NMIs.
/// - **Entry contract**: The generated symbol must only be entered via FE-level
///   hardware exception/NMI vectoring, never called as an ordinary function.
#[macro_export]
macro_rules! rh850_fe_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        const _: extern "C" fn() = $handler;
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        $vis unsafe extern "C" fn $isr() {
            core::arch::naked_asm!(
                "pushsp r1-r2",
                "pushsp r6-r19",
                "pushsp r30-r31",
                "jarl {handler}, r31",
                "popsp r30-r31",
                "popsp r6-r19",
                "popsp r1-r2",
                "feret",
                handler = sym $handler,
            );
        }
    };
}

/// Generates a hardware-register-banked EI interrupt trampoline (`resbank` + `eiret`).
///
/// # Safety
/// - **Handler ABI**: `$handler` must have the exact `extern "C" fn()` signature
///   (enforced at compile time).
/// - **No unwinding**: `$handler` must never panic/unwind across the naked ISR
///   boundary; unwinding out of a register-banked ISR trampoline is immediate
///   undefined behavior.
/// - **RH850 `RBIP` register-bank setup**: The Register Bank Base Pointer
///   ([`sr::RBIP`], `SR18, 2`) and hardware register-bank save mechanism must be
///   configured and enabled for this interrupt priority level with sufficient
///   free bank depth; otherwise hardware will not save caller-saved registers on
///   entry and `resbank` will corrupt CPU state or fault.
/// - **Entry contract**: The generated symbol must only be entered via a
///   hardware-banked EI interrupt vector, never called as an ordinary function.
#[macro_export]
macro_rules! rh850_banked_isr {
    ($vis:vis $isr:ident => $handler:path) => {
        const _: extern "C" fn() = $handler;
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        $vis unsafe extern "C" fn $isr() {
            core::arch::naked_asm!(
                "jarl {handler}, r31",
                "resbank",
                "eiret",
                handler = sym $handler,
            );
        }
    };
}
