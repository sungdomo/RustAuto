//! Typed TriCore hardware trap diagnostics, CSFR capture, and handler
//! registration macros.
//!
//! Provides diagnostic parity with Infineon iLLD `IfxCpu_Trap` and
//! `IfxCpu_Trap_extractTrapInfo`:
//! - [`TrapClass`] enumerates hardware trap classes `0..=7`.
//! - [`TrapInfo`] is a `#[repr(C)]` snapshot capturing trap class, TIN (`d15`),
//!   return address (`a11`), `PCXI`, `PSW`, fault CSFRs (`DSTR`, `DEADD`,
//!   `DATR`, `PSTR`, `PIEAR`), and `CORE_ID`.
//! - [`capture_trap_info`] extracts a [`TrapInfo`] record without heap
//!   allocation or extra CSA frames.
//! - [`crate::tricore_trap!`] binds a typed `extern "C" fn(&TrapInfo)` handler
//!   to any weak trap vector symbol in `bsp/common/tricore_traptab.inc` (both
//!   standard `.traptab_tc0` classes and TC1.8 `.hvtab_tc0` hypervisor classes),
//!   with an explicit `FCX`/`LCX` depletion guard on Class 3 (Context
//!   Management) traps to prevent double-trap CSA exhaustion.

use core::ptr::read_volatile;

/// TriCore hardware trap class (`0..=7`), matching Infineon iLLD
/// `IfxCpu_Trap_Class`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TrapClass {
    /// Class 0: Memory Management Unit (MMU) — `_trap_class0_mmu`.
    Mmu = 0,
    /// Class 1: Internal Protection Traps — `_trap_class1_protection`.
    InternalProtection = 1,
    /// Class 2: Instruction Errors — `_trap_class2_instruction`.
    InstructionErrors = 2,
    /// Class 3: Context Management (`FCD`/`FCU`/`CSU`/`CTYP`/`NEST`) — `_trap_class3_context`.
    ContextManagement = 3,
    /// Class 4: System Bus and Peripheral Errors — `_trap_class4_bus`.
    SystemBusAndPeripheralErrors = 4,
    /// Class 5: Assertion Traps (`trapv`/`trapsv`) — `_trap_class5_assertion`.
    Assertion = 5,
    /// Class 6: System Call (`syscall`) — `_trap_class6_syscall`.
    SystemCall = 6,
    /// Class 7: Non-Maskable Interrupt (NMI) — `_trap_class7_nmi`.
    NonMaskableInterrupt = 7,
}

impl TrapClass {
    /// Decode a raw trap class number (`0..=7`) into a [`TrapClass`].
    #[inline(always)]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Mmu),
            1 => Some(Self::InternalProtection),
            2 => Some(Self::InstructionErrors),
            3 => Some(Self::ContextManagement),
            4 => Some(Self::SystemBusAndPeripheralErrors),
            5 => Some(Self::Assertion),
            6 => Some(Self::SystemCall),
            7 => Some(Self::NonMaskableInterrupt),
            _ => None,
        }
    }

    /// Return the numeric TriCore trap class (`0..=7`).
    #[inline(always)]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Return the weak BSP trap symbol name in `bsp/common/tricore_traptab.inc`.
    #[inline(always)]
    pub const fn symbol_name(self) -> &'static str {
        match self {
            Self::Mmu => "_trap_class0_mmu",
            Self::InternalProtection => "_trap_class1_protection",
            Self::InstructionErrors => "_trap_class2_instruction",
            Self::ContextManagement => "_trap_class3_context",
            Self::SystemBusAndPeripheralErrors => "_trap_class4_bus",
            Self::Assertion => "_trap_class5_assertion",
            Self::SystemCall => "_trap_class6_syscall",
            Self::NonMaskableInterrupt => "_trap_class7_nmi",
        }
    }

    /// Return the weak TC1.8 hypervisor trap symbol name in
    /// `bsp/common/tricore_traptab.inc`.
    #[inline(always)]
    pub const fn hv_symbol_name(self) -> &'static str {
        match self {
            Self::Mmu => "_hv_trap_class0_hvcall",
            Self::InternalProtection => "_hv_trap_class1",
            Self::InstructionErrors => "_hv_trap_class2",
            Self::ContextManagement => "_hv_trap_class3",
            Self::SystemBusAndPeripheralErrors => "_hv_trap_class4",
            Self::Assertion => "_hv_trap_class5",
            Self::SystemCall => "_hv_trap_class6",
            Self::NonMaskableInterrupt => "_hv_trap_class7",
        }
    }
}

/// Diagnostic snapshot of a TriCore hardware trap.
///
/// Matches Infineon iLLD `IfxCpu_Trap`, extended with `PCXI`, `PSW`, and
/// synchronous/asynchronous data and program fault CSFRs.
///
/// The `#[repr(C)]` layout (11 × `u32` = 44 bytes) matches the exact field
/// offsets written by the default trap stubs in `bsp/common/tricore_traptab.inc`
/// into [`_rustauto_last_trap`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TrapInfo {
    /// Trap class (`0..=7`, see [`TrapClass`]). Offset `0`.
    pub trap_class: u32,
    /// Trap Identification Number (`TIN`, hardware `d15` on trap entry). Offset `4`.
    pub tin: u32,
    /// Trap return address (`a11` on trap entry; faulting or next PC). Offset `8`.
    pub return_addr: u32,
    /// Previous Context Information (`PCXI`, CSFR `0xFE00`). Offset `12`.
    pub pcxi: u32,
    /// Program Status Word (`PSW`, CSFR `0xFE04`). Offset `16`.
    pub psw: u32,
    /// Data Synchronous Trap Register (`DSTR`, CSFR `0x9010`). Offset `20`.
    pub dstr: u32,
    /// Data Error Address Register (`DEADD`, CSFR `0x901C`). Offset `24`.
    pub deadd: u32,
    /// Data Asynchronous Trap Register (`DATR`, CSFR `0x9018`). Offset `28`.
    pub datr: u32,
    /// Program Synchronous Trap Register (`PSTR`, CSFR `0x9200`). Offset `32`.
    pub pstr: u32,
    /// Program Integrity Error Address Register (`PIEAR`, CSFR `0x9210`). Offset `36`.
    pub piear: u32,
    /// Core Identification Register (`CORE_ID`, CSFR `0xFE1C`). Offset `40`.
    pub core_id: u32,
}

impl TrapInfo {
    /// Return a zero-initialized [`TrapInfo`] suitable for `static` storage.
    #[inline(always)]
    pub const fn empty() -> Self {
        Self {
            trap_class: 0,
            tin: 0,
            return_addr: 0,
            pcxi: 0,
            psw: 0,
            dstr: 0,
            deadd: 0,
            datr: 0,
            pstr: 0,
            piear: 0,
            core_id: 0,
        }
    }

    /// Decode [`Self::trap_class`] into a typed [`TrapClass`], if in `0..=7`.
    #[inline(always)]
    pub const fn class(&self) -> Option<TrapClass> {
        TrapClass::from_raw(self.trap_class)
    }

    /// Return the 3-bit TriCore CPU ID (`CORE_ID & 0x7`), matching iLLD
    /// `IfxCpu_Trap::tCpu`.
    #[inline(always)]
    pub const fn cpu_id(&self) -> u32 {
        self.core_id & 0x7
    }
}

// Global diagnostic record populated by the default BSP trap stubs
// (`_default_trap_handler` / `_default_hv_trap_handler`) in
// `bsp/common/tricore_traptab.inc` and by Class 3 (`ContextManagement`)
// handlers before halting or dispatching.
//
// Defined weakly by `bsp/common/tricore_traptab.inc` and
// `runtime/c/crt/tricore_crt0.s` on TriCore targets so crates embedding
// startup assembly via `global_asm!` remain fat-LTO-safe without duplicate
// symbol collisions. On non-TriCore hosts, a zero-initialized definition is
// provided for unit tests.
//
// Exported as `_rustauto_last_trap` so GDB, TRACE32, and
// `bsp/common/rustauto_gdb.py` can inspect it directly.
#[cfg(target_arch = "tricore")]
unsafe extern "C" {
    /// Target-side weak 44-byte diagnostic record provided by startup assembly.
    pub static mut _rustauto_last_trap: TrapInfo;
}

/// Global diagnostic record backing [`last_trap`] on non-TriCore hosts.
///
/// Defined weakly by `bsp/common/tricore_traptab.inc` and
/// `runtime/c/crt/tricore_crt0.s` on TriCore targets.
#[cfg(not(target_arch = "tricore"))]
#[unsafe(no_mangle)]
pub static mut _rustauto_last_trap: TrapInfo = TrapInfo::empty();

/// Return a volatile snapshot of [`_rustauto_last_trap`].
#[inline(always)]
pub fn last_trap() -> TrapInfo {
    // SAFETY: `_rustauto_last_trap` is a valid `#[repr(C)]` static of `u32`
    // fields populated by trap handlers before halting or dispatching.
    unsafe { read_volatile(&raw const _rustauto_last_trap) }
}

/// Capture a [`TrapInfo`] snapshot for `(trap_class, tin, return_addr)` by
/// reading `PCXI`, `PSW`, `DSTR`, `DEADD`, `DATR`, `PSTR`, `PIEAR`, and
/// `CORE_ID` CSFRs.
///
/// Matches Infineon iLLD `IfxCpu_Trap_extractTrapInfo`, extended with return
/// address and fault CSFR capture. Marked `#[inline(always)]` so calling it
/// inside a trap handler allocates no additional CSA frame.
///
/// # Safety
/// Must be called in supervisor (or hypervisor) mode where reading TriCore
/// core and memory-fault CSFRs via `mfcr` is permitted.
#[inline(always)]
pub unsafe fn capture_trap_info(trap_class: TrapClass, tin: u32, return_addr: u32) -> TrapInfo {
    unsafe {
        TrapInfo {
            trap_class: trap_class.as_u32(),
            tin,
            return_addr,
            pcxi: crate::mfcr::<{ crate::csfr::PCXI }>(),
            psw: crate::mfcr::<{ crate::csfr::PSW }>(),
            dstr: crate::mfcr::<{ crate::csfr::DSTR }>(),
            deadd: crate::mfcr::<{ crate::csfr::DEADD }>(),
            datr: crate::mfcr::<{ crate::csfr::DATR }>(),
            pstr: crate::mfcr::<{ crate::csfr::PSTR }>(),
            piear: crate::mfcr::<{ crate::csfr::PIEAR }>(),
            core_id: crate::mfcr::<{ crate::csfr::CORE_ID }>(),
        }
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tricore_trap_emit_standard {
    ($sym:literal, $class_num:literal, $ret_inst:literal, $handler:path) => {
        const _: () = {
            let _: unsafe extern "C" fn(&$crate::trap::TrapInfo) = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text.",
                $sym,
                ",\"ax\",@progbits\n",
                ".globl ",
                $sym,
                "\n",
                ".p2align 1\n",
                $sym,
                ":\n",
                "mov d14, ",
                $class_num,
                "\n",
                "mfcr d12, 0xFE00\n",
                "mfcr d13, 0xFE04\n",
                "mov.aa a12, a11\n",
                "svlcx\n",
                "sub.a a10, 48\n",
                "st.w [a10]0, d14\n",
                "st.w [a10]4, d15\n",
                "mov.d d2, a12\n",
                "st.w [a10]8, d2\n",
                "st.w [a10]12, d12\n",
                "st.w [a10]16, d13\n",
                "mfcr d2, 0x9010\n",
                "st.w [a10]20, d2\n",
                "mfcr d2, 0x901C\n",
                "st.w [a10]24, d2\n",
                "mfcr d2, 0x9018\n",
                "st.w [a10]28, d2\n",
                "mfcr d2, 0x9200\n",
                "st.w [a10]32, d2\n",
                "mfcr d2, 0x9210\n",
                "st.w [a10]36, d2\n",
                "mfcr d2, 0xFE1C\n",
                "st.w [a10]40, d2\n",
                "mov.aa a4, a10\n",
                "call {handler}\n",
                "lea a10, [a10]48\n",
                "rslcx\n",
                $ret_inst,
                "\n",
            ),
            handler = sym $handler,
        );
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tricore_trap_emit_class3 {
    ($sym:literal, $ret_inst:literal, $handler:path) => {
        const _: () = {
            let _: unsafe extern "C" fn(&$crate::trap::TrapInfo) = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text.",
                $sym,
                ",\"ax\",@progbits\n",
                ".globl ",
                $sym,
                "\n",
                ".p2align 1\n",
                $sym,
                ":\n",
                "mov d14, 3\n",
                "movh d12, hi:_rustauto_last_trap\n",
                "addi d12, d12, lo:_rustauto_last_trap\n",
                "mov.a a12, d12\n",
                "st.w [a12]0, d14\n",
                "st.w [a12]4, d15\n",
                "mov.d d12, a11\n",
                "st.w [a12]8, d12\n",
                "mfcr d12, 0xFE00\n",
                "st.w [a12]12, d12\n",
                "mfcr d12, 0xFE04\n",
                "st.w [a12]16, d12\n",
                "mfcr d12, 0x9010\n",
                "st.w [a12]20, d12\n",
                "mfcr d12, 0x901C\n",
                "st.w [a12]24, d12\n",
                "mfcr d12, 0x9018\n",
                "st.w [a12]28, d12\n",
                "mfcr d12, 0x9200\n",
                "st.w [a12]32, d12\n",
                "mfcr d12, 0x9210\n",
                "st.w [a12]36, d12\n",
                "mfcr d12, 0xFE1C\n",
                "st.w [a12]40, d12\n",
                "mfcr d12, 0xFE38\n",
                "extr.u d12, d12, 0, 20\n",
                "jz d12, 1f\n",
                "mfcr d13, 0xFE3C\n",
                "extr.u d13, d13, 0, 20\n",
                "jeq d12, d13, 1f\n",
                "svlcx\n",
                "mov.aa a4, a12\n",
                "call {handler}\n",
                "rslcx\n",
                $ret_inst,
                "\n",
                "1:\n",
                "debug\n",
                "j 1b\n",
            ),
            handler = sym $handler,
        );
    };
}

/// Bind a typed Rust trap handler (`extern "C" fn(&TrapInfo)` or
/// `unsafe extern "C" fn(&TrapInfo)`) to a weak TriCore trap class vector
/// symbol in `bsp/common/tricore_traptab.inc`.
///
/// # Forms
/// - Standard `BTV` (`.traptab_tc0`, returns via `rfe`):
///   - `tricore_trap!(Mmu, my_handler);` (`_trap_class0_mmu`)
///   - `tricore_trap!(InternalProtection, my_handler);` (`_trap_class1_protection`)
///   - `tricore_trap!(InstructionErrors, my_handler);` (`_trap_class2_instruction`)
///   - `tricore_trap!(ContextManagement, my_handler);` (`_trap_class3_context`, with `FCX`/`LCX` depletion guard)
///   - `tricore_trap!(SystemBusAndPeripheralErrors, my_handler);` (`_trap_class4_bus`)
///   - `tricore_trap!(Assertion, my_handler);` (`_trap_class5_assertion`)
///   - `tricore_trap!(SystemCall, my_handler);` (`_trap_class6_syscall`)
///   - `tricore_trap!(NonMaskableInterrupt, my_handler);` (`_trap_class7_nmi`)
/// - TC1.8 Hypervisor `BHV` (`.hvtab_tc0`, returns via `rfh`):
///   - `tricore_trap!(hv, HvCall, my_hv_handler);` or `tricore_trap!(hv, Mmu, my_hv_handler);` (`_hv_trap_class0_hvcall`)
///   - `tricore_trap!(hv, InternalProtection, my_hv_handler);` / `Class1` (`_hv_trap_class1`)
///   - `tricore_trap!(hv, InstructionErrors, my_hv_handler);` / `Class2` (`_hv_trap_class2`)
///   - `tricore_trap!(hv, ContextManagement, my_hv_handler);` / `Class3` (`_hv_trap_class3`, with `FCX`/`LCX` depletion guard)
///   - `tricore_trap!(hv, SystemBusAndPeripheralErrors, my_hv_handler);` / `Class4` (`_hv_trap_class4`)
///   - `tricore_trap!(hv, Assertion, my_hv_handler);` / `Class5` (`_hv_trap_class5`)
///   - `tricore_trap!(hv, SystemCall, my_hv_handler);` / `Class6` (`_hv_trap_class6`)
///   - `tricore_trap!(hv, NonMaskableInterrupt, my_hv_handler);` / `Class7` (`_hv_trap_class7`)
///
/// # Class 3 (Context Management) CSA Depletion Guard
/// When binding `ContextManagement` (or `hv, ContextManagement`), the
/// generated trampoline writes [`crate::trap::TrapInfo`] directly into
/// [`crate::trap::_rustauto_last_trap`] using only upper-context registers
/// without allocating a CSA frame. It then checks `FCX` (`0xFE38`) against
/// zero and `LCX` (`0xFE3C`): if `FCX` is depleted, it halts safely with
/// `debug` instead of executing `svlcx`/`call`, preventing a recursive
/// double-trap. Because all cores share the single global
/// `_rustauto_last_trap` slot without locking, this Class 3 trampoline assumes
/// single-core or non-concurrent Class 3 fault capture.
///
/// # Safety
/// - `$handler` must have the signature `extern "C" fn(&TrapInfo)` or
///   `unsafe extern "C" fn(&TrapInfo)` (verified at compile time) and must
///   never unwind across the hardware trap boundary.
/// - For non-Class-3 traps, the CSA free list (`FCX`/`LCX`) and stack pointer
///   (`a10`) must have room for `svlcx`, the 48-byte `TrapInfo` frame, and
///   `$handler`'s call depth.
/// - Hypervisor (`hv, ...`) forms require TC1.8 virtualization (`+hv`) and a
///   configured `BHV` pointing to `.hvtab_tc0`.
#[macro_export]
macro_rules! tricore_trap {
    (Mmu, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class0_mmu", "0", "rfe", $handler);
    };
    (Class0, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class0_mmu", "0", "rfe", $handler);
    };
    (InternalProtection, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class1_protection", "1", "rfe", $handler);
    };
    (Class1, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class1_protection", "1", "rfe", $handler);
    };
    (InstructionErrors, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class2_instruction", "2", "rfe", $handler);
    };
    (Class2, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class2_instruction", "2", "rfe", $handler);
    };
    (ContextManagement, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_class3!("_trap_class3_context", "rfe", $handler);
    };
    (Class3, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_class3!("_trap_class3_context", "rfe", $handler);
    };
    (SystemBusAndPeripheralErrors, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class4_bus", "4", "rfe", $handler);
    };
    (Class4, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class4_bus", "4", "rfe", $handler);
    };
    (Assertion, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class5_assertion", "5", "rfe", $handler);
    };
    (Class5, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class5_assertion", "5", "rfe", $handler);
    };
    (SystemCall, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class6_syscall", "6", "rfe", $handler);
    };
    (Class6, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class6_syscall", "6", "rfe", $handler);
    };
    (NonMaskableInterrupt, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class7_nmi", "7", "rfe", $handler);
    };
    (Class7, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_trap_class7_nmi", "7", "rfe", $handler);
    };
    (hv, HvCall, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class0_hvcall", "0", "rfh", $handler);
    };
    (hv, Mmu, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class0_hvcall", "0", "rfh", $handler);
    };
    (hv, Class0, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class0_hvcall", "0", "rfh", $handler);
    };
    (hv, InternalProtection, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class1", "1", "rfh", $handler);
    };
    (hv, Class1, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class1", "1", "rfh", $handler);
    };
    (hv, InstructionErrors, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class2", "2", "rfh", $handler);
    };
    (hv, Class2, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class2", "2", "rfh", $handler);
    };
    (hv, ContextManagement, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_class3!("_hv_trap_class3", "rfh", $handler);
    };
    (hv, Class3, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_class3!("_hv_trap_class3", "rfh", $handler);
    };
    (hv, SystemBusAndPeripheralErrors, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class4", "4", "rfh", $handler);
    };
    (hv, Class4, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class4", "4", "rfh", $handler);
    };
    (hv, Assertion, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class5", "5", "rfh", $handler);
    };
    (hv, Class5, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class5", "5", "rfh", $handler);
    };
    (hv, SystemCall, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class6", "6", "rfh", $handler);
    };
    (hv, Class6, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class6", "6", "rfh", $handler);
    };
    (hv, NonMaskableInterrupt, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class7", "7", "rfh", $handler);
    };
    (hv, Class7, $handler:path $(,)?) => {
        $crate::__tricore_trap_emit_standard!("_hv_trap_class7", "7", "rfh", $handler);
    };
}
