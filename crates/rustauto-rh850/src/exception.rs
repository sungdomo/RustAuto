//! Typed Renesas RH850 exception diagnostics, system-register capture, and
//! vector registration macros.
//!
//! Provides structured exception handling and default halt-stub diagnostics:
//! - [`ExceptionVector`] enumerates all 31 non-reset weak vector symbols in
//!   `bsp/common/rh850_vectors.inc` (`0x010`..`0x1F0`).
//! - [`ExceptionInfo`] is a `#[repr(C)]` snapshot capturing the vector slot ID,
//!   `FEIC`, `EIIC`, `FEPC`, `EIPC`, `PSW`, `MEA`, `MEI`, and `PEID`.
//! - [`capture_exception_info`] reads those system registers using the
//!   existing [`crate::sr::id`] descriptors without heap allocation.
//! - [`crate::rh850_exception!`] overrides any weak exception vector symbol in
//!   `bsp/common/rh850_vectors.inc` and invokes a typed
//!   `extern "C" fn(&ExceptionInfo)` handler before returning via `feret`
//!   (for FE-level vectors) or `eiret` (for EI-level vectors).

use core::ptr::read_volatile;

/// `PSW.NP` (bit 7): FE-level exception in progress flag.
pub const PSW_NP_MASK: u32 = 1 << 7;

/// Non-reset exception and interrupt vector slots (`1..=31`, offsets
/// `0x010`..`0x1F0`) defined in `bsp/common/rh850_vectors.inc`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExceptionVector {
    /// Slot 1 (`0x010`): System Error (`SYSERR`, FE-level) — `_syserr_handler`.
    Syserr = 1,
    /// Slot 2 (`0x020`): Hypervisor Trap (`HVTRAP`, EI-level) — `_hvtrap_handler`.
    Hvtrap = 2,
    /// Slot 3 (`0x030`): FE-Level Software Trap (`FETRAP`, FE-level) — `_fetrap_handler`.
    Fetrap = 3,
    /// Slot 4 (`0x040`): EI-Level Software Trap 0 (`TRAP0`, EI-level) — `_trap0_handler`.
    Trap0 = 4,
    /// Slot 5 (`0x050`): EI-Level Software Trap 1 (`TRAP1`, EI-level) — `_trap1_handler`.
    Trap1 = 5,
    /// Slot 6 (`0x060`): Reserved Instruction Exception (`RIE`, EI-level) — `_rie_handler`.
    Rie = 6,
    /// Slot 7 (`0x070`): Floating-Point / FXU Exception (`FPE`/`FXE`, EI-level) — `_fpe_handler`.
    Fpe = 7,
    /// Slot 8 (`0x080`): Coprocessor Unusable Exception (`UCPOP`, EI-level) — `_ucpop_handler`.
    Ucpop = 8,
    /// Slot 9 (`0x090`): Memory Protection Exception (`MIP`/`MDP`, FE-level) — `_mip_handler`.
    Mip = 9,
    /// Slot 10 (`0x0A0`): Privilege Instruction Exception (`PIE`, EI-level) — `_pie_handler`.
    Pie = 10,
    /// Slot 11 (`0x0B0`): Reserved vector slot — `_rfu_0b0_handler`.
    Rfu0b0 = 11,
    /// Slot 12 (`0x0C0`): Misaligned Access Exception (`MAE`, EI-level) — `_mae_handler`.
    Mae = 12,
    /// Slot 13 (`0x0D0`): Reserved vector slot — `_rfu_0d0_handler`.
    Rfu0d0 = 13,
    /// Slot 14 (`0x0E0`): FE-Level Non-Maskable Interrupt (`FENMI`, FE-level) — `_fenmi_handler`.
    Fenmi = 14,
    /// Slot 15 (`0x0F0`): FE-Level Maskable Interrupt (`FEINT`, FE-level) — `_feint_handler`.
    Feint = 15,
    /// Slot 16 (`0x100`): Direct-vector EIINT priority 0 — `_eiint0_handler`.
    Eiint0 = 16,
    /// Slot 17 (`0x110`): Direct-vector EIINT priority 1 — `_eiint1_handler`.
    Eiint1 = 17,
    /// Slot 18 (`0x120`): Direct-vector EIINT priority 2 — `_eiint2_handler`.
    Eiint2 = 18,
    /// Slot 19 (`0x130`): Direct-vector EIINT priority 3 — `_eiint3_handler`.
    Eiint3 = 19,
    /// Slot 20 (`0x140`): Direct-vector EIINT priority 4 — `_eiint4_handler`.
    Eiint4 = 20,
    /// Slot 21 (`0x150`): Direct-vector EIINT priority 5 — `_eiint5_handler`.
    Eiint5 = 21,
    /// Slot 22 (`0x160`): Direct-vector EIINT priority 6 — `_eiint6_handler`.
    Eiint6 = 22,
    /// Slot 23 (`0x170`): Direct-vector EIINT priority 7 — `_eiint7_handler`.
    Eiint7 = 23,
    /// Slot 24 (`0x180`): Direct-vector EIINT priority 8 — `_eiint8_handler`.
    Eiint8 = 24,
    /// Slot 25 (`0x190`): Direct-vector EIINT priority 9 — `_eiint9_handler`.
    Eiint9 = 25,
    /// Slot 26 (`0x1A0`): Direct-vector EIINT priority 10 — `_eiint10_handler`.
    Eiint10 = 26,
    /// Slot 27 (`0x1B0`): Direct-vector EIINT priority 11 — `_eiint11_handler`.
    Eiint11 = 27,
    /// Slot 28 (`0x1C0`): Direct-vector EIINT priority 12 — `_eiint12_handler`.
    Eiint12 = 28,
    /// Slot 29 (`0x1D0`): Direct-vector EIINT priority 13 — `_eiint13_handler`.
    Eiint13 = 29,
    /// Slot 30 (`0x1E0`): Direct-vector EIINT priority 14 — `_eiint14_handler`.
    Eiint14 = 30,
    /// Slot 31 (`0x1F0`): Direct-vector EIINT priority 15 — `_eiint15_handler`.
    Eiint15 = 31,
}

impl ExceptionVector {
    /// Decode a raw vector slot ID (`1..=31`) into an [`ExceptionVector`].
    #[inline(always)]
    pub const fn from_slot(slot: u32) -> Option<Self> {
        match slot {
            1 => Some(Self::Syserr),
            2 => Some(Self::Hvtrap),
            3 => Some(Self::Fetrap),
            4 => Some(Self::Trap0),
            5 => Some(Self::Trap1),
            6 => Some(Self::Rie),
            7 => Some(Self::Fpe),
            8 => Some(Self::Ucpop),
            9 => Some(Self::Mip),
            10 => Some(Self::Pie),
            11 => Some(Self::Rfu0b0),
            12 => Some(Self::Mae),
            13 => Some(Self::Rfu0d0),
            14 => Some(Self::Fenmi),
            15 => Some(Self::Feint),
            16 => Some(Self::Eiint0),
            17 => Some(Self::Eiint1),
            18 => Some(Self::Eiint2),
            19 => Some(Self::Eiint3),
            20 => Some(Self::Eiint4),
            21 => Some(Self::Eiint5),
            22 => Some(Self::Eiint6),
            23 => Some(Self::Eiint7),
            24 => Some(Self::Eiint8),
            25 => Some(Self::Eiint9),
            26 => Some(Self::Eiint10),
            27 => Some(Self::Eiint11),
            28 => Some(Self::Eiint12),
            29 => Some(Self::Eiint13),
            30 => Some(Self::Eiint14),
            31 => Some(Self::Eiint15),
            _ => None,
        }
    }

    /// Return the 1-based vector slot ID (`1..=31`).
    #[inline(always)]
    pub const fn slot_id(self) -> u32 {
        self as u32
    }

    /// Return `true` if this vector is an FE-level exception returning via
    /// `feret` (`SYSERR`, `FETRAP`, `MIP`/`MDP`, `FENMI`, `FEINT`), or `false`
    /// for EI-level exceptions returning via `eiret`.
    #[inline(always)]
    pub const fn is_fe_level(self) -> bool {
        matches!(
            self,
            Self::Syserr | Self::Fetrap | Self::Mip | Self::Fenmi | Self::Feint
        )
    }

    /// Return the weak BSP symbol name in `bsp/common/rh850_vectors.inc`.
    #[inline(always)]
    pub const fn symbol_name(self) -> &'static str {
        match self {
            Self::Syserr => "_syserr_handler",
            Self::Hvtrap => "_hvtrap_handler",
            Self::Fetrap => "_fetrap_handler",
            Self::Trap0 => "_trap0_handler",
            Self::Trap1 => "_trap1_handler",
            Self::Rie => "_rie_handler",
            Self::Fpe => "_fpe_handler",
            Self::Ucpop => "_ucpop_handler",
            Self::Mip => "_mip_handler",
            Self::Pie => "_pie_handler",
            Self::Rfu0b0 => "_rfu_0b0_handler",
            Self::Mae => "_mae_handler",
            Self::Rfu0d0 => "_rfu_0d0_handler",
            Self::Fenmi => "_fenmi_handler",
            Self::Feint => "_feint_handler",
            Self::Eiint0 => "_eiint0_handler",
            Self::Eiint1 => "_eiint1_handler",
            Self::Eiint2 => "_eiint2_handler",
            Self::Eiint3 => "_eiint3_handler",
            Self::Eiint4 => "_eiint4_handler",
            Self::Eiint5 => "_eiint5_handler",
            Self::Eiint6 => "_eiint6_handler",
            Self::Eiint7 => "_eiint7_handler",
            Self::Eiint8 => "_eiint8_handler",
            Self::Eiint9 => "_eiint9_handler",
            Self::Eiint10 => "_eiint10_handler",
            Self::Eiint11 => "_eiint11_handler",
            Self::Eiint12 => "_eiint12_handler",
            Self::Eiint13 => "_eiint13_handler",
            Self::Eiint14 => "_eiint14_handler",
            Self::Eiint15 => "_eiint15_handler",
        }
    }
}

/// Diagnostic snapshot of an RH850 hardware exception.
///
/// The `#[repr(C)]` layout (9 × `u32` = 36 bytes) matches the exact field
/// offsets written by `_default_exception_handler` in
/// `bsp/common/rh850_vectors.inc` into [`_rustauto_last_exception`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExceptionInfo {
    /// Vector slot ID (`1..=31`, matching `0x010`..`0x1F0`, or `0` if unknown). Offset `0`.
    pub vector_slot: u32,
    /// FE-level exception cause register (`FEIC`, `SR14, 0`). Offset `4`.
    pub feic: u32,
    /// EI-level exception cause register (`EIIC`, `SR13, 0`). Offset `8`.
    pub eiic: u32,
    /// FE-level exception return PC (`FEPC`, `SR2, 0`). Offset `12`.
    pub fepc: u32,
    /// EI-level exception return PC (`EIPC`, `SR0, 0`). Offset `16`.
    pub eipc: u32,
    /// Program Status Word (`PSW`, `SR5, 0`). Offset `20`.
    pub psw: u32,
    /// Memory Error Address (`MEA`, `SR6, 2`). Offset `24`.
    pub mea: u32,
    /// Memory Error Information (`MEI`, `SR8, 2`). Offset `28`.
    pub mei: u32,
    /// Processor Element ID (`PEID`, `SR0, 2`). Offset `32`.
    pub peid: u32,
}

impl ExceptionInfo {
    /// Return a zero-initialized [`ExceptionInfo`] suitable for `static` storage.
    #[inline(always)]
    pub const fn empty() -> Self {
        Self {
            vector_slot: 0,
            feic: 0,
            eiic: 0,
            fepc: 0,
            eipc: 0,
            psw: 0,
            mea: 0,
            mei: 0,
            peid: 0,
        }
    }

    /// Decode [`Self::vector_slot`] into an [`ExceptionVector`], if in `1..=31`.
    #[inline(always)]
    pub const fn vector(&self) -> Option<ExceptionVector> {
        ExceptionVector::from_slot(self.vector_slot)
    }

    /// Return `true` if this snapshot represents an FE-level exception (either
    /// from an FE-level vector slot or with `PSW.NP == 1`).
    #[inline(always)]
    pub const fn is_fe_level(&self) -> bool {
        if let Some(vec) = self.vector() {
            vec.is_fe_level()
        } else {
            (self.psw & PSW_NP_MASK) != 0
        }
    }

    /// Return the active exception cause code (`FEIC` for FE-level exceptions,
    /// `EIIC` for EI-level exceptions).
    #[inline(always)]
    pub const fn cause_code(&self) -> u32 {
        if self.is_fe_level() {
            self.feic
        } else {
            self.eiic
        }
    }

    /// Return the active exception return PC (`FEPC` for FE-level exceptions,
    /// `EIPC` for EI-level exceptions).
    #[inline(always)]
    pub const fn return_pc(&self) -> u32 {
        if self.is_fe_level() {
            self.fepc
        } else {
            self.eipc
        }
    }

    /// Return the 3-bit Processor Element number (`PEID & 0x7`).
    #[inline(always)]
    pub const fn pe_number(&self) -> u32 {
        self.peid & 0x7
    }
}

// Global diagnostic record populated by `_default_exception_handler` in
// `bsp/common/rh850_vectors.inc` before halting.
//
// Defined weakly by `bsp/common/rh850_vectors.inc` (included in `start.s`,
// `start_ram.s`, and `runtime/c/crt/rh850_crt0.s`) on RH850 targets so crates
// embedding startup assembly via `global_asm!` remain fat-LTO-safe without
// duplicate symbol collisions. On non-RH850 hosts, a zero-initialized
// definition is provided for unit tests.
//
// Exported as `_rustauto_last_exception` so GDB, TRACE32, and
// `bsp/common/rustauto_gdb.py` can inspect it directly.
#[cfg(target_arch = "rh850")]
unsafe extern "C" {
    /// Target-side weak 36-byte diagnostic record provided by startup assembly.
    pub static mut _rustauto_last_exception: ExceptionInfo;
}

/// Global diagnostic record backing [`last_exception`] on non-RH850 hosts.
///
/// Defined weakly by `bsp/common/rh850_vectors.inc` on RH850 targets.
#[cfg(not(target_arch = "rh850"))]
#[unsafe(no_mangle)]
pub static mut _rustauto_last_exception: ExceptionInfo = ExceptionInfo::empty();

/// Return a volatile snapshot of [`_rustauto_last_exception`].
#[inline(always)]
pub fn last_exception() -> ExceptionInfo {
    // SAFETY: `_rustauto_last_exception` is a valid `#[repr(C)]` static of
    // `u32` fields populated by the default exception handler before halting.
    unsafe { read_volatile(&raw const _rustauto_last_exception) }
}

/// Capture an [`ExceptionInfo`] snapshot from RH850 exception and memory-error
/// system registers (`FEIC`, `EIIC`, `FEPC`, `EIPC`, `PSW`, `MEA`, `MEI`, and
/// `PEID`) using the existing descriptors in [`crate::sr::id`].
///
/// # Safety
/// Must be called in supervisor mode (`PSW.UM == 0`) where reading RH850
/// exception and memory-error system registers via `stsr` is permitted.
#[inline(always)]
pub unsafe fn capture_exception_info(vector_slot: u32) -> ExceptionInfo {
    unsafe {
        ExceptionInfo {
            vector_slot,
            feic: crate::read_sr::<{ crate::sr::id::FEIC }>(),
            eiic: crate::read_sr::<{ crate::sr::id::EIIC }>(),
            fepc: crate::read_sr::<{ crate::sr::id::FEPC }>(),
            eipc: crate::read_sr::<{ crate::sr::id::EIPC }>(),
            psw: crate::read_sr::<{ crate::sr::id::PSW }>(),
            mea: crate::read_sr::<{ crate::sr::id::MEA }>(),
            mei: crate::read_sr::<{ crate::sr::id::MEI }>(),
            peid: crate::read_sr::<{ crate::sr::id::PEID }>(),
        }
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! __rh850_exception_emit {
    ($sym:literal, $slot:literal, $ret_inst:literal, $handler:path) => {
        const _: () = {
            let _: unsafe extern "C" fn(&$crate::exception::ExceptionInfo) = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text.",
                $sym,
                ",\"ax\",@progbits\n",
                ".globl ",
                $sym,
                "\n",
                ".p2align 2\n",
                $sym,
                ":\n",
                "pushsp r1-r2\n",
                "pushsp r6-r19\n",
                "pushsp r30-r31\n",
                "addi -40, r3, r3\n",
                "mov ",
                $slot,
                ", r7\n",
                "st.w r7, 0[r3]\n",
                "stsr 14, r7, 0\n",
                "st.w r7, 4[r3]\n",
                "stsr 13, r7, 0\n",
                "st.w r7, 8[r3]\n",
                "stsr 2, r7, 0\n",
                "st.w r7, 12[r3]\n",
                "stsr 0, r7, 0\n",
                "st.w r7, 16[r3]\n",
                "stsr 5, r7, 0\n",
                "st.w r7, 20[r3]\n",
                "stsr 6, r7, 2\n",
                "st.w r7, 24[r3]\n",
                "stsr 8, r7, 2\n",
                "st.w r7, 28[r3]\n",
                "stsr 0, r7, 2\n",
                "st.w r7, 32[r3]\n",
                "mov r3, r6\n",
                "jarl {handler}, r31\n",
                "addi 40, r3, r3\n",
                "popsp r30-r31\n",
                "popsp r6-r19\n",
                "popsp r1-r2\n",
                $ret_inst,
                "\n",
            ),
            handler = sym $handler,
        );
    };
}

/// Override any weak RH850 exception vector symbol in
/// `bsp/common/rh850_vectors.inc` and invoke a typed Rust handler
/// (`extern "C" fn(&ExceptionInfo)` or `unsafe extern "C" fn(&ExceptionInfo)`).
///
/// The generated trampoline preserves caller-saved GPRs (`r1`–`r2`, `r6`–`r19`,
/// `r30`–`r31`), captures `FEIC`, `EIIC`, `FEPC`, `EIPC`, `PSW`, `MEA`, `MEI`,
/// and `PEID` into a stack-allocated [`crate::exception::ExceptionInfo`],
/// passes `&ExceptionInfo` in `r6`, invokes `$handler`, restores registers, and
/// returns via `feret` (for FE-level vectors: `Syserr`, `Fetrap`, `Mip`,
/// `Fenmi`, `Feint`) or `eiret` (for all EI-level vectors).
///
/// # Supported Vector Names
/// `Syserr`, `Hvtrap`, `Fetrap`, `Trap0`, `Trap1`, `Rie`, `Fpe`, `Ucpop`,
/// `Mip`, `Pie`, `Rfu0b0`, `Mae`, `Rfu0d0`, `Fenmi`, `Feint`, and
/// `Eiint0`..`Eiint15`.
///
/// # Safety
/// - `$handler` must have the signature `extern "C" fn(&ExceptionInfo)` or
///   `unsafe extern "C" fn(&ExceptionInfo)` (enforced at compile time) and
///   must never unwind across the hardware exception boundary.
/// - The active stack pointer (`r3`) must have room for the saved GPR frame
///   (72 bytes), the 40-byte `ExceptionInfo` frame, and `$handler`'s stack
///   usage.
#[macro_export]
macro_rules! rh850_exception {
    (Syserr, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_syserr_handler", "1", "feret", $handler);
    };
    (Hvtrap, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_hvtrap_handler", "2", "eiret", $handler);
    };
    (Fetrap, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_fetrap_handler", "3", "feret", $handler);
    };
    (Trap0, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_trap0_handler", "4", "eiret", $handler);
    };
    (Trap1, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_trap1_handler", "5", "eiret", $handler);
    };
    (Rie, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_rie_handler", "6", "eiret", $handler);
    };
    (Fpe, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_fpe_handler", "7", "eiret", $handler);
    };
    (Ucpop, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_ucpop_handler", "8", "eiret", $handler);
    };
    (Mip, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_mip_handler", "9", "feret", $handler);
    };
    (Pie, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_pie_handler", "10", "eiret", $handler);
    };
    (Rfu0b0, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_rfu_0b0_handler", "11", "eiret", $handler);
    };
    (Mae, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_mae_handler", "12", "eiret", $handler);
    };
    (Rfu0d0, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_rfu_0d0_handler", "13", "eiret", $handler);
    };
    (Fenmi, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_fenmi_handler", "14", "feret", $handler);
    };
    (Feint, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_feint_handler", "15", "feret", $handler);
    };
    (Eiint0, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint0_handler", "16", "eiret", $handler);
    };
    (Eiint1, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint1_handler", "17", "eiret", $handler);
    };
    (Eiint2, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint2_handler", "18", "eiret", $handler);
    };
    (Eiint3, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint3_handler", "19", "eiret", $handler);
    };
    (Eiint4, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint4_handler", "20", "eiret", $handler);
    };
    (Eiint5, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint5_handler", "21", "eiret", $handler);
    };
    (Eiint6, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint6_handler", "22", "eiret", $handler);
    };
    (Eiint7, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint7_handler", "23", "eiret", $handler);
    };
    (Eiint8, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint8_handler", "24", "eiret", $handler);
    };
    (Eiint9, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint9_handler", "25", "eiret", $handler);
    };
    (Eiint10, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint10_handler", "26", "eiret", $handler);
    };
    (Eiint11, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint11_handler", "27", "eiret", $handler);
    };
    (Eiint12, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint12_handler", "28", "eiret", $handler);
    };
    (Eiint13, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint13_handler", "29", "eiret", $handler);
    };
    (Eiint14, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint14_handler", "30", "eiret", $handler);
    };
    (Eiint15, $handler:path $(,)?) => {
        $crate::__rh850_exception_emit!("_eiint15_handler", "31", "eiret", $handler);
    };
}
