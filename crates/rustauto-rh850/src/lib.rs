#![no_std]

//! Low-level `#![no_std]` HAL for Renesas RH850G3M / RH850G4MH / RH850/U2B.
//!
//! Provides zero-overhead wrappers over system register access (`stsr`/`ldsr`),
//! barriers, caches, MPU/GSR block transfer, traps, and EI/FE/banked ISR
//! trampolines.

/// Named `(regID, selID)` constants for RH850 system registers.
pub mod sr {
    pub const EIPC: (u8, u8) = (0, 0);
    pub const EIPSW: (u8, u8) = (1, 0);
    pub const FEPC: (u8, u8) = (2, 0);
    pub const FEPSW: (u8, u8) = (3, 0);
    pub const PSW: (u8, u8) = (5, 0);
    pub const FPSR: (u8, u8) = (6, 0);
    pub const FPEPC: (u8, u8) = (7, 0);
    pub const FPST: (u8, u8) = (8, 0);
    pub const FPCC: (u8, u8) = (9, 0);
    pub const EIIC: (u8, u8) = (13, 0);
    pub const FEIC: (u8, u8) = (14, 0);
    pub const CTPC: (u8, u8) = (16, 0);
    pub const CTPSW: (u8, u8) = (17, 0);
    pub const CTBP: (u8, u8) = (20, 0);
    pub const EIWR: (u8, u8) = (28, 0);
    pub const FEWR: (u8, u8) = (29, 0);

    pub const EBASE: (u8, u8) = (3, 1);
    pub const INTBP: (u8, u8) = (4, 1);
    pub const PID: (u8, u8) = (6, 1);
    pub const SCCFG: (u8, u8) = (11, 1);
    pub const SCBP: (u8, u8) = (12, 1);
    pub const MCTL: (u8, u8) = (13, 1);

    pub const PEID: (u8, u8) = (0, 2);
    pub const BMID: (u8, u8) = (1, 2);
    pub const MEA: (u8, u8) = (6, 2);
    pub const MEI: (u8, u8) = (8, 2);
    pub const RBIP: (u8, u8) = (18, 2);

    // G4MH Virtualization (RH850G4MH Virtualization HW UM)
    pub const PSWH: (u8, u8) = (15, 0);
    pub const EIPSWH: (u8, u8) = (18, 0);
    pub const FEPSWH: (u8, u8) = (19, 0);
    pub const HVCFG: (u8, u8) = (16, 1);
    pub const GMCFG: (u8, u8) = (17, 1);
    pub const HVSB: (u8, u8) = (20, 1);
    pub const GMPSW: (u8, u8) = (5, 9);
    pub const GMEBASE: (u8, u8) = (19, 9);
    pub const GMPEID: (u8, u8) = (30, 9);

    // FXU extended floating-point control/status (RH850/U2B HW UM)
    pub const FXSR: (u8, u8) = (6, 10);

    // PMU 64-bit timestamp counter (RH850/U2B HW UM)
    pub const TSCOUNTL: (u8, u8) = (0, 11);
    pub const TSCOUNTH: (u8, u8) = (1, 11);
    pub const TSCTRL: (u8, u8) = (2, 11);
}


/// Enable and optionally reset the 64-bit PMU timestamp counter (`TSCTRL.CEN = 1`).
///
/// # Safety
/// Writes supervisor-only timestamp control registers (`TSCOUNTL`/`TSCOUNTH`/`TSCTRL`).
#[inline(always)]
pub unsafe fn enable_tscount(reset: bool) {
    unsafe {
        if reset {
            ldsr::<{ sr::TSCTRL.0 }, { sr::TSCTRL.1 }>(0);
            ldsr::<{ sr::TSCOUNTL.0 }, { sr::TSCOUNTL.1 }>(0);
            ldsr::<{ sr::TSCOUNTH.0 }, { sr::TSCOUNTH.1 }>(0);
        }
        ldsr::<{ sr::TSCTRL.0 }, { sr::TSCTRL.1 }>(1);
        syncp();
    }
}

/// Read the 64-bit PMU timestamp counter (`TSCOUNTH:TSCOUNTL`) coherently.
#[inline(always)]
pub fn read_tscount64() -> u64 {
    loop {
        // SAFETY: TSCOUNTL/TSCOUNTH are readable in UM and SV modes per U2B HW UM.
        let hi1 = unsafe { stsr::<{ sr::TSCOUNTH.0 }, { sr::TSCOUNTH.1 }>() };
        let lo = unsafe { stsr::<{ sr::TSCOUNTL.0 }, { sr::TSCOUNTL.1 }>() };
        let hi2 = unsafe { stsr::<{ sr::TSCOUNTH.0 }, { sr::TSCOUNTH.1 }>() };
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
            options(nomem, nostack, preserves_flags),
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
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[inline(always)]
pub fn syncm() {
    unsafe { core::arch::asm!("syncm", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn syncp() {
    unsafe { core::arch::asm!("syncp", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn synci() {
    unsafe { core::arch::asm!("synci", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn synce() {
    unsafe { core::arch::asm!("synce", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn di() {
    unsafe { core::arch::asm!("di", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn ei() {
    unsafe { core::arch::asm!("ei", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn halt() {
    unsafe { core::arch::asm!("halt", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn snooze() {
    unsafe { core::arch::asm!("snooze", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub fn cll() {
    unsafe { core::arch::asm!("cll", options(nomem, nostack, preserves_flags)) }
}

#[inline(always)]
pub unsafe fn fetrap<const VEC: u8>() {
    const {
        assert!(VEC >= 1 && VEC <= 15, "fetrap vector must be in 1..15");
    }
    unsafe {
        core::arch::asm!(
            "fetrap {vec}",
            vec = const VEC,
            options(nomem, nostack, preserves_flags),
        );
    }
}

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

#[inline(always)]
pub unsafe fn syscall<const VEC: u8>() {
    unsafe {
        core::arch::asm!(
            "syscall {vec}",
            vec = const VEC,
            options(nomem, nostack),
        );
    }
}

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
            options(nomem, nostack),
        );
    }
}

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

/// Generates an EI-level hardware interrupt trampoline (`eiret`) around an `extern "C" fn()`.
#[macro_export]
macro_rules! rh850_ei_isr {
    ($vis:vis $isr:ident => $handler:path) => {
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
#[macro_export]
macro_rules! rh850_fe_isr {
    ($vis:vis $isr:ident => $handler:path) => {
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
#[macro_export]
macro_rules! rh850_banked_isr {
    ($vis:vis $isr:ident => $handler:path) => {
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
