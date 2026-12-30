//! Register-protection helpers for AURIX TC3xx (`ENDINIT` / Safety `ENDINIT`)
//! and AURIX TC4xx (`PROT` state machine).
//!
//! On AURIX TC3xx (TC1.6.2), critical SCU and peripheral registers are guarded
//! by per-CPU `ENDINIT` (`SCU_WDTCPUxCON0`) and system-wide Safety `ENDINIT`
//! (`SCU_WDTSCON0`). On AURIX TC4xx (TC1.8), `ENDINIT` is replaced by
//! per-module `PROT` protection registers (`PROTSE` / `PROTCSE`).

/// Error returned when a bounded `ENDINIT` state transition fails to complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndinitError {
    /// `WDTCON0.ENDINIT` did not match the requested state within the configured
    /// polling budget.
    Timeout,
}

pub use tc4xx::ProtError;

/// AURIX TC3xx SCU `ENDINIT` and Safety `ENDINIT` register-protection helpers.
pub mod tc3xx {
    use core::marker::PhantomData;
    use core::ptr::{read_volatile, write_volatile};

    pub use super::EndinitError;
    use crate::{dsync, isync};

    /// Base address of the AURIX TC3xx System Control Unit (`SCU`).
    pub const SCU_BASE: usize = 0xF003_6000;
    /// Safety Watchdog Control Register 0 (`SCU_WDTSCON0`, `0xF003_60F0`).
    pub const SCU_WDTSCON0: usize = SCU_BASE + 0x00F0;
    /// CPU0 Watchdog Control Register 0 (`SCU_WDTCPU0CON0`, `0xF003_6100`).
    pub const SCU_WDTCPU0CON0: usize = SCU_BASE + 0x0100;
    /// Byte stride between consecutive `SCU_WDTCPUx` register blocks (`0x0C`).
    pub const SCU_WDTCPU_STRIDE: usize = 0x0C;
    /// Maximum supported CPU index on TC39x (`0..=5`).
    pub const MAX_CPU_INDEX: u8 = 5;

    /// `WDTCON0.ENDINIT` bit mask (bit 0).
    pub const WDTCON0_ENDINIT_MASK: u32 = 1 << 0;
    /// `WDTCON0.LCK` bit mask (bit 1).
    pub const WDTCON0_LCK_MASK: u32 = 1 << 1;
    /// `WDTCON0.PW` bitfield mask (bits `[15:2]`).
    pub const WDTCON0_PW_MASK: u32 = 0xFFFC;
    /// Hardware read-inversion mask for `WDTCON0.PW[7:2]` (bits `[7:2]`).
    pub const WDTCON0_PW_INVERT_MASK: u32 = 0x00FC;
    /// Default polling budget for [`write_endinit`] state-transition readback.
    pub const DEFAULT_TIMEOUT_LOOPS: u32 = 10_000;

    /// Return the MMIO address of `SCU_WDTCPU<cpu>CON0`.
    ///
    /// # Panics
    /// Panics if `cpu > MAX_CPU_INDEX` (`5`).
    #[inline(always)]
    pub const fn cpu_wdtcon0_addr(cpu: u8) -> usize {
        assert!(cpu <= MAX_CPU_INDEX, "TC3xx CPU index must be in 0..=5");
        SCU_WDTCPU0CON0 + (cpu as usize) * SCU_WDTCPU_STRIDE
    }

    /// Encode the Password Access word for a TC3xx `WDTCON0` value.
    ///
    /// In TC3xx hardware, bits `[7:2]` of `PW` are read inverted, so a valid
    /// Password Access XORs those bits back (`^ 0x00FC`), clears `LCK` (bit 1),
    /// and sets `ENDINIT` (bit 0) to `1`.
    #[inline(always)]
    pub const fn encode_password_access(con0: u32) -> u32 {
        (con0 & 0xFFFF_0000)
            | ((con0 & WDTCON0_PW_MASK) ^ WDTCON0_PW_INVERT_MASK)
            | WDTCON0_ENDINIT_MASK
    }

    /// Encode the Modify Access word for a TC3xx `WDTCON0` value.
    ///
    /// Sets `LCK = 1` (bit 1) to commit the requested `endinit` bit (`false` to
    /// clear/unlock, `true` to set/lock) while preserving `REL` and `PW`.
    #[inline(always)]
    pub const fn encode_modify_access(con0: u32, endinit: bool) -> u32 {
        let base = (con0 & 0xFFFF_0000)
            | ((con0 & WDTCON0_PW_MASK) ^ WDTCON0_PW_INVERT_MASK)
            | WDTCON0_LCK_MASK;
        if endinit {
            base | WDTCON0_ENDINIT_MASK
        } else {
            base
        }
    }

    /// Read the uninverted 14-bit password field (`PW`) from a `WDTCON0` register.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC3xx `SCU_WDT*CON0` MMIO register.
    #[inline(always)]
    pub unsafe fn read_password(con0_addr: usize) -> u16 {
        let con0 = unsafe { read_volatile(con0_addr as *const u32) };
        (((con0 & WDTCON0_PW_MASK) ^ WDTCON0_PW_INVERT_MASK) >> 2) as u16
    }

    /// Read the uninverted password for `SCU_WDTCPU<cpu>CON0`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and privilege to access `SCU_WDTCPUxCON0`.
    #[inline(always)]
    pub unsafe fn read_cpu_password(cpu: u8) -> u16 {
        unsafe { read_password(cpu_wdtcon0_addr(cpu)) }
    }

    /// Read the uninverted password for `SCU_WDTSCON0` (Safety Watchdog).
    ///
    /// # Safety
    /// Requires TC3xx silicon and privilege to access `SCU_WDTSCON0`.
    #[inline(always)]
    pub unsafe fn read_safety_password() -> u16 {
        unsafe { read_password(SCU_WDTSCON0) }
    }

    /// Execute the two-step Password Access + Modify Access sequence on `con0_addr`
    /// to set or clear `ENDINIT`, polling at most `timeout_loops` times for the
    /// hardware state bit to match.
    ///
    /// Returns `Err(EndinitError::Timeout)` if `WDTCON0.ENDINIT` does not match
    /// `endinit` within `timeout_loops` polling iterations.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC3xx `SCU_WDT*CON0` register and the
    /// caller must hold supervisor privilege. Clearing `ENDINIT` unlocks
    /// safety-critical registers until re-locked.
    #[inline]
    pub unsafe fn try_write_endinit(
        con0_addr: usize,
        endinit: bool,
        timeout_loops: u32,
    ) -> Result<(), EndinitError> {
        let ptr = con0_addr as *mut u32;
        unsafe {
            let con0 = read_volatile(ptr);
            // Step 1: Password Access (unlock CON0 by clearing LCK = 0).
            write_volatile(ptr, encode_password_access(con0));
            dsync();
            // Step 2: Modify Access (commit ENDINIT and re-lock CON0 with LCK = 1).
            write_volatile(ptr, encode_modify_access(con0, endinit));
            dsync();
            // Read back until hardware reflects the requested ENDINIT state or budget expires.
            let target_bit = u32::from(endinit);
            let mut remaining = timeout_loops;
            while (read_volatile(ptr) & WDTCON0_ENDINIT_MASK) != target_bit {
                if remaining == 0 {
                    isync();
                    return Err(EndinitError::Timeout);
                }
                remaining -= 1;
                core::hint::spin_loop();
            }
            isync();
        }
        Ok(())
    }

    /// Execute the two-step Password Access + Modify Access sequence on `con0_addr`
    /// to set or clear `ENDINIT`, bounded by [`DEFAULT_TIMEOUT_LOOPS`].
    ///
    /// Callers that need to detect a stalled watchdog transition should use
    /// [`try_write_endinit`] directly.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC3xx `SCU_WDT*CON0` register and the
    /// caller must hold supervisor privilege. Clearing `ENDINIT` unlocks
    /// safety-critical registers until re-locked.
    #[inline]
    pub unsafe fn write_endinit(con0_addr: usize, endinit: bool) {
        let _ = unsafe { try_write_endinit(con0_addr, endinit, DEFAULT_TIMEOUT_LOOPS) };
    }

    /// Clear CPU `ENDINIT` for `cpu` (`0..=5`) to unlock CPU-protected registers.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. The caller must re-lock
    /// `ENDINIT` via [`set_cpu_endinit`] promptly before the watchdog times out.
    #[inline]
    pub unsafe fn clear_cpu_endinit(cpu: u8) {
        unsafe { write_endinit(cpu_wdtcon0_addr(cpu), false) }
    }

    /// Set CPU `ENDINIT` for `cpu` (`0..=5`) to re-lock CPU-protected registers.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn set_cpu_endinit(cpu: u8) {
        unsafe { write_endinit(cpu_wdtcon0_addr(cpu), true) }
    }

    /// Clear Safety `ENDINIT` (`SCU_WDTSCON0`) to unlock safety-protected registers.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. The caller must re-lock
    /// Safety `ENDINIT` via [`set_safety_endinit`] promptly.
    #[inline]
    pub unsafe fn clear_safety_endinit() {
        unsafe { write_endinit(SCU_WDTSCON0, false) }
    }

    /// Set Safety `ENDINIT` (`SCU_WDTSCON0`) to re-lock safety-protected registers.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn set_safety_endinit() {
        unsafe { write_endinit(SCU_WDTSCON0, true) }
    }

    /// Scoped RAII guard that clears a CPU `ENDINIT` bit on entry and re-locks
    /// it on drop.
    ///
    /// Dropping this guard re-sets `ENDINIT` on normal scope exit, early
    /// returns, and stack unwinding (`panic = "unwind"`).
    ///
    /// This type is `!Send` and `!Sync` so that an `ENDINIT` unlock acquired on
    /// one core cannot be transferred to another.
    #[must_use = "dropping the guard immediately re-locks CPU ENDINIT"]
    pub struct CpuEndinitGuard {
        con0_addr: usize,
        _not_send: PhantomData<*mut ()>,
    }

    impl CpuEndinitGuard {
        /// Clear CPU `ENDINIT` for `cpu` (`0..=5`) and return a guard that
        /// re-locks it when dropped.
        ///
        /// # Warning
        /// This infallible helper silently ignores [`EndinitError::Timeout`] if
        /// hardware fails to clear `ENDINIT` within [`DEFAULT_TIMEOUT_LOOPS`].
        /// Prefer [`CpuEndinitGuard::try_unlock`] to detect stalled unlocks.
        ///
        /// # Panics
        /// Panics if `cpu > MAX_CPU_INDEX` (`5`).
        ///
        /// # Safety
        /// Requires TC3xx silicon and supervisor privilege. Protected registers
        /// must be left in a consistent state before the guard is dropped.
        #[inline]
        pub unsafe fn unlock(cpu: u8) -> Self {
            unsafe { Self::unlock_addr(cpu_wdtcon0_addr(cpu)) }
        }

        /// Clear CPU `ENDINIT` for `cpu` (`0..=5`) and return a guard that
        /// re-locks it when dropped, returning `Err(EndinitError::Timeout)` if
        /// `WDTCON0.ENDINIT` does not clear within [`DEFAULT_TIMEOUT_LOOPS`].
        ///
        /// # Panics
        /// Panics if `cpu > MAX_CPU_INDEX` (`5`).
        ///
        /// # Safety
        /// Requires TC3xx silicon and supervisor privilege. Protected registers
        /// must be left in a consistent state before the guard is dropped.
        #[inline]
        pub unsafe fn try_unlock(cpu: u8) -> Result<Self, EndinitError> {
            unsafe { Self::try_unlock_addr(cpu_wdtcon0_addr(cpu)) }
        }

        /// Clear `ENDINIT` at `con0_addr` and return a guard that re-locks it
        /// when dropped.
        ///
        /// # Warning
        /// This infallible helper silently ignores [`EndinitError::Timeout`] if
        /// hardware fails to clear `ENDINIT` within [`DEFAULT_TIMEOUT_LOOPS`].
        /// Prefer [`CpuEndinitGuard::try_unlock_addr`] to detect stalled unlocks.
        ///
        /// # Safety
        /// `con0_addr` must point to a valid TC3xx `SCU_WDTCPUxCON0` MMIO
        /// register and the caller must hold supervisor privilege.
        #[inline]
        pub unsafe fn unlock_addr(con0_addr: usize) -> Self {
            unsafe { write_endinit(con0_addr, false) };
            Self {
                con0_addr,
                _not_send: PhantomData,
            }
        }

        /// Clear `ENDINIT` at `con0_addr` and return a guard that re-locks it
        /// when dropped, returning `Err(EndinitError::Timeout)` if
        /// `WDTCON0.ENDINIT` does not clear within [`DEFAULT_TIMEOUT_LOOPS`].
        ///
        /// # Safety
        /// `con0_addr` must point to a valid TC3xx `SCU_WDTCPUxCON0` MMIO
        /// register and the caller must hold supervisor privilege.
        #[inline]
        pub unsafe fn try_unlock_addr(con0_addr: usize) -> Result<Self, EndinitError> {
            unsafe { try_write_endinit(con0_addr, false, DEFAULT_TIMEOUT_LOOPS)? };
            Ok(Self {
                con0_addr,
                _not_send: PhantomData,
            })
        }

        /// Return the `SCU_WDTCPUxCON0` MMIO address managed by this guard.
        #[inline(always)]
        pub const fn con0_addr(&self) -> usize {
            self.con0_addr
        }
    }

    impl Drop for CpuEndinitGuard {
        #[inline]
        fn drop(&mut self) {
            // SAFETY: `self.con0_addr` was validated by the caller when
            // constructing this guard via `unlock`, `unlock_addr`, `try_unlock`,
            // or `try_unlock_addr`.
            unsafe { write_endinit(self.con0_addr, true) };
        }
    }

    /// Scoped RAII guard that clears Safety `ENDINIT` (`SCU_WDTSCON0`) on entry
    /// and re-locks it on drop.
    ///
    /// Dropping this guard re-sets Safety `ENDINIT` on normal scope exit, early
    /// returns, and stack unwinding (`panic = "unwind"`).
    ///
    /// This type is `!Send` and `!Sync` so that a Safety `ENDINIT` unlock
    /// acquired on one core cannot be transferred to another.
    #[must_use = "dropping the guard immediately re-locks Safety ENDINIT"]
    pub struct SafetyEndinitGuard {
        con0_addr: usize,
        _not_send: PhantomData<*mut ()>,
    }

    impl SafetyEndinitGuard {
        /// Clear Safety `ENDINIT` (`SCU_WDTSCON0`) and return a guard that
        /// re-locks it when dropped.
        ///
        /// # Warning
        /// This infallible helper silently ignores [`EndinitError::Timeout`] if
        /// hardware fails to clear Safety `ENDINIT` within
        /// [`DEFAULT_TIMEOUT_LOOPS`]. Prefer [`SafetyEndinitGuard::try_unlock`]
        /// to detect stalled unlocks.
        ///
        /// # Safety
        /// Requires TC3xx silicon and supervisor privilege. Safety-critical
        /// registers must be left in a consistent state before the guard is
        /// dropped.
        #[inline]
        pub unsafe fn unlock() -> Self {
            unsafe { clear_safety_endinit() };
            Self {
                con0_addr: SCU_WDTSCON0,
                _not_send: PhantomData,
            }
        }

        /// Clear Safety `ENDINIT` (`SCU_WDTSCON0`) and return a guard that
        /// re-locks it when dropped, returning `Err(EndinitError::Timeout)` if
        /// `SCU_WDTSCON0.ENDINIT` does not clear within
        /// [`DEFAULT_TIMEOUT_LOOPS`].
        ///
        /// # Safety
        /// Requires TC3xx silicon and supervisor privilege. Safety-critical
        /// registers must be left in a consistent state before the guard is
        /// dropped.
        #[inline]
        pub unsafe fn try_unlock() -> Result<Self, EndinitError> {
            unsafe { Self::try_unlock_addr(SCU_WDTSCON0) }
        }

        /// Clear Safety `ENDINIT` at `con0_addr` and return a guard that
        /// re-locks it when dropped, returning `Err(EndinitError::Timeout)` if
        /// `WDTCON0.ENDINIT` does not clear within [`DEFAULT_TIMEOUT_LOOPS`].
        ///
        /// # Safety
        /// `con0_addr` must point to a valid TC3xx `SCU_WDTSCON0` MMIO register
        /// and the caller must hold supervisor privilege.
        #[inline]
        pub unsafe fn try_unlock_addr(con0_addr: usize) -> Result<Self, EndinitError> {
            unsafe { try_write_endinit(con0_addr, false, DEFAULT_TIMEOUT_LOOPS)? };
            Ok(Self {
                con0_addr,
                _not_send: PhantomData,
            })
        }

        /// Return the `SCU_WDTSCON0` MMIO address managed by this guard.
        #[inline(always)]
        pub const fn con0_addr(&self) -> usize {
            self.con0_addr
        }
    }

    impl Drop for SafetyEndinitGuard {
        #[inline]
        fn drop(&mut self) {
            // SAFETY: `self.con0_addr` was validated by the caller when
            // constructing this guard via `unlock`, `try_unlock`, or
            // `try_unlock_addr`.
            unsafe { write_endinit(self.con0_addr, true) };
        }
    }

    /// Read the active TriCore CPU index (`0..=MAX_CPU_INDEX`) from `CORE_ID`,
    /// falling back to `0` if `CORE_ID[2:0]` exceeds [`MAX_CPU_INDEX`].
    ///
    /// # Safety
    /// Requires TriCore silicon and privilege to execute `mfcr CORE_ID`.
    #[inline(always)]
    pub unsafe fn current_cpu_id() -> u8 {
        let raw_core = (unsafe { crate::mfcr::<{ crate::csfr::CORE_ID }>() } & 0x7) as u8;
        if raw_core > MAX_CPU_INDEX {
            0
        } else {
            raw_core
        }
    }

    /// Execute closure `f` with CPU `ENDINIT` cleared for `cpu`, re-locking
    /// `ENDINIT` when `f` returns or unwinds.
    ///
    /// # Warning
    /// Silently ignores [`EndinitError::Timeout`] on unlock. Callers that need
    /// to handle unlock timeouts should use [`try_with_cpu_endinit_unlocked`].
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. `f` must not trigger an
    /// unrecoverable trap or leave protected registers in an inconsistent state.
    #[deprecated(note = "use try_with_cpu_endinit_unlocked to detect ENDINIT unlock timeouts")]
    #[inline]
    pub unsafe fn with_cpu_endinit_unlocked<R>(cpu: u8, f: impl FnOnce() -> R) -> R {
        let _guard = unsafe { CpuEndinitGuard::unlock(cpu) };
        f()
    }

    /// Execute closure `f` with CPU `ENDINIT` cleared for `cpu` (`0..=5`),
    /// returning `Err(EndinitError::Timeout)` without invoking `f` if
    /// `SCU_WDTCPUxCON0.ENDINIT` does not clear within [`DEFAULT_TIMEOUT_LOOPS`],
    /// and re-locking `ENDINIT` when `f` returns or unwinds.
    ///
    /// # Panics
    /// Panics if `cpu > MAX_CPU_INDEX` (`5`).
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. `f` must not trigger an
    /// unrecoverable trap or leave protected registers in an inconsistent state.
    #[inline]
    pub unsafe fn try_with_cpu_endinit_unlocked<R>(
        cpu: u8,
        f: impl FnOnce() -> R,
    ) -> Result<R, EndinitError> {
        let _guard = unsafe { CpuEndinitGuard::try_unlock(cpu)? };
        Ok(f())
    }

    /// Execute closure `f` with Safety `ENDINIT` cleared, re-locking Safety
    /// `ENDINIT` when `f` returns or unwinds.
    ///
    /// # Warning
    /// Silently ignores [`EndinitError::Timeout`] on unlock. Callers that need
    /// to handle unlock timeouts should use [`try_with_safety_endinit_unlocked`].
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. `f` must not trigger an
    /// unrecoverable trap or leave safety-critical registers inconsistent.
    #[deprecated(
        note = "use try_with_safety_endinit_unlocked to detect Safety ENDINIT unlock timeouts"
    )]
    #[inline]
    pub unsafe fn with_safety_endinit_unlocked<R>(f: impl FnOnce() -> R) -> R {
        let _guard = unsafe { SafetyEndinitGuard::unlock() };
        f()
    }

    /// Execute closure `f` with Safety `ENDINIT` (`SCU_WDTSCON0`) cleared,
    /// returning `Err(EndinitError::Timeout)` without invoking `f` if
    /// `SCU_WDTSCON0.ENDINIT` does not clear within [`DEFAULT_TIMEOUT_LOOPS`],
    /// and re-locking Safety `ENDINIT` when `f` returns or unwinds.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. `f` must not trigger an
    /// unrecoverable trap or leave safety-critical registers inconsistent.
    #[inline]
    pub unsafe fn try_with_safety_endinit_unlocked<R>(
        f: impl FnOnce() -> R,
    ) -> Result<R, EndinitError> {
        let _guard = unsafe { SafetyEndinitGuard::try_unlock()? };
        Ok(f())
    }
}

/// AURIX TC4xx (TC1.8) per-module `PROT` register-protection helpers.
pub mod tc4xx {
    use core::marker::PhantomData;
    use core::ptr::{read_volatile, write_volatile};

    use crate::{dsync, isync};

    /// SMM / Clock module `PROTSE` register (`0xF006_0000`).
    pub const SMM_PROTSE: usize = 0xF006_0000;
    /// Watchdog Timer Unit (`WTU`) `PROTSE` register (`0xF003_2000`).
    pub const WTU_PROTSE: usize = 0xF003_2000;
    /// CPU0 `PROTSE` register (`0xF880_0000`).
    pub const CPU0_PROTSE: usize = 0xF880_0000;
    /// Byte stride between consecutive CPU `PROTSE` blocks (`0x4_0000`).
    pub const CPU_PROT_STRIDE: usize = 0x0004_0000;

    /// `PROT.STATE` bitfield mask (bits `[2:0]`).
    pub const PROT_STATE_MASK: u32 = 0x7;
    /// `PROT.SWEN` state write-enable bit (bit 3).
    pub const PROT_SWEN_MASK: u32 = 1 << 3;

    /// AURIX TC4xx `PROT` state machine states (`PROT.STATE[2:0]`).
    #[repr(u32)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ProtState {
        /// Initial post-reset state (`0b000`).
        Init = 0b000,
        /// Normal protected run state (`0b001`).
        Run = 0b001,
        /// Unlocked configuration state (`0b010`).
        Config = 0b010,
        /// Secure configuration state (`0b011`).
        ConfigSec = 0b011,
        /// Secure check state (`0b100`).
        CheckSec = 0b100,
        /// Secure run state (`0b101`).
        RunSec = 0b101,
        /// Permanently locked run state until reset (`0b110`).
        RunLock = 0b110,
    }

    /// Error returned when a TC4xx `PROT` state transition is rejected or does
    /// not take effect on read-back (for example, when `PROT.STATE` is
    /// [`ProtState::RunLock`] or the current bus master lacks APU permission).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ProtError {
        /// `PROT.STATE` read-back did not match the requested target state.
        StateTransitionDenied {
            /// Target `PROT.STATE` requested by the caller.
            requested: ProtState,
            /// Raw `PROT.STATE[2:0]` value observed on read-back.
            observed: u32,
        },
    }

    /// Return the MMIO address of `CPU<cpu>_PROTSE` (`cpu` in `0..=5`).
    ///
    /// # Panics
    /// Panics if `cpu > 5`.
    #[inline(always)]
    pub const fn cpu_protse_addr(cpu: u8) -> usize {
        assert!(cpu <= 5, "TC4xx CPU index must be in 0..=5");
        CPU0_PROTSE + (cpu as usize) * CPU_PROT_STRIDE
    }

    /// Encode a `PROT` register write word for transitioning to `state`.
    #[inline(always)]
    pub const fn encode_state_write(state: ProtState) -> u32 {
        (state as u32) | PROT_SWEN_MASK
    }

    /// Read the current raw `PROT.STATE` field (`bits [2:0]`) from `prot_addr`.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register.
    #[inline(always)]
    pub unsafe fn read_state(prot_addr: usize) -> u32 {
        (unsafe { read_volatile(prot_addr as *const u32) }) & PROT_STATE_MASK
    }

    /// Request a `PROT` state transition on `prot_addr` by writing `STATE | SWEN`.
    ///
    /// # Warning
    /// This helper does not verify `PROT.STATE` on read-back; denied
    /// transitions (for example under [`ProtState::RunLock`] or APU
    /// restrictions) fail silently. Prefer [`try_set_state`] to verify that the
    /// transition succeeded.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
    /// current bus master must be permitted by the module's APU/owner rules.
    #[inline]
    pub unsafe fn set_state(prot_addr: usize, state: ProtState) {
        unsafe {
            write_volatile(prot_addr as *mut u32, encode_state_write(state));
            dsync();
            isync();
        }
    }

    /// Request a `PROT` state transition on `prot_addr` by writing `STATE | SWEN`
    /// and verify via `PROT.STATE` read-back that hardware entered `state`.
    ///
    /// Returns `Err(ProtError::StateTransitionDenied { requested, observed })`
    /// if `PROT.STATE` does not match `state` after the write and barriers.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
    /// current bus master must be permitted by the module's APU/owner rules.
    #[inline]
    pub unsafe fn try_set_state(prot_addr: usize, state: ProtState) -> Result<(), ProtError> {
        unsafe {
            set_state(prot_addr, state);
            let observed = read_state(prot_addr);
            if observed != state as u32 {
                return Err(ProtError::StateTransitionDenied {
                    requested: state,
                    observed,
                });
            }
        }
        Ok(())
    }

    /// Transition a TC4xx `PROT` register into [`ProtState::Config`] to unlock
    /// protected module configuration registers.
    ///
    /// # Warning
    /// Does not verify `PROT.STATE` on read-back. Prefer [`try_unlock_config`]
    /// or [`ProtConfigGuard::try_unlock`] to detect denied transitions.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register. The caller
    /// should re-lock via [`lock_run`] after completing configuration writes.
    #[inline]
    pub unsafe fn unlock_config(prot_addr: usize) {
        unsafe { set_state(prot_addr, ProtState::Config) }
    }

    /// Transition a TC4xx `PROT` register into [`ProtState::Config`] and verify
    /// via `PROT.STATE` read-back that the transition succeeded.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register. The caller
    /// should re-lock via [`lock_run`] or [`try_lock_run`] after completing
    /// configuration writes.
    #[inline]
    pub unsafe fn try_unlock_config(prot_addr: usize) -> Result<(), ProtError> {
        unsafe { try_set_state(prot_addr, ProtState::Config) }
    }

    /// Transition a TC4xx `PROT` register into [`ProtState::Run`] to lock
    /// protected module configuration registers.
    ///
    /// # Warning
    /// Does not verify `PROT.STATE` on read-back. Prefer [`try_lock_run`] when
    /// verification of the lock transition is required.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register.
    #[inline]
    pub unsafe fn lock_run(prot_addr: usize) {
        unsafe { set_state(prot_addr, ProtState::Run) }
    }

    /// Transition a TC4xx `PROT` register into [`ProtState::Run`] and verify
    /// via `PROT.STATE` read-back that the transition succeeded.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register.
    #[inline]
    pub unsafe fn try_lock_run(prot_addr: usize) -> Result<(), ProtError> {
        unsafe { try_set_state(prot_addr, ProtState::Run) }
    }

    /// Scoped RAII guard that transitions a TC4xx `PROT` register into
    /// [`ProtState::Config`] on entry and restores [`ProtState::Run`] on drop.
    ///
    /// Dropping this guard re-locks `PROT` on normal scope exit, early returns,
    /// and stack unwinding (`panic = "unwind"`).
    ///
    /// This type is `!Send` and `!Sync` so that a `PROT` unlock acquired on one
    /// core cannot be transferred to another.
    #[must_use = "dropping the guard immediately transitions PROT back to Run"]
    pub struct ProtConfigGuard {
        prot_addr: usize,
        _not_send: PhantomData<*mut ()>,
    }

    impl ProtConfigGuard {
        /// Transition `prot_addr` into [`ProtState::Config`] and return a guard
        /// that restores [`ProtState::Run`] when dropped.
        ///
        /// # Warning
        /// This infallible helper does not verify `PROT.STATE` on read-back;
        /// denied transitions (for example under [`ProtState::RunLock`] or APU
        /// restrictions) fail silently. Prefer [`ProtConfigGuard::try_unlock`]
        /// to detect denied unlocks.
        ///
        /// # Safety
        /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
        /// current master must have permission to transition its state.
        #[deprecated(note = "use ProtConfigGuard::try_unlock to verify PROT.STATE transitions")]
        #[inline]
        pub unsafe fn unlock(prot_addr: usize) -> Self {
            unsafe { unlock_config(prot_addr) };
            Self {
                prot_addr,
                _not_send: PhantomData,
            }
        }

        /// Transition `prot_addr` into [`ProtState::Config`], verify via
        /// `PROT.STATE` read-back that the transition succeeded, and return a
        /// guard that restores [`ProtState::Run`] when dropped.
        ///
        /// Returns `Err(ProtError::StateTransitionDenied { .. })` without
        /// constructing a guard if hardware refuses the transition.
        ///
        /// # Safety
        /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
        /// current master must have permission to transition its state.
        #[inline]
        pub unsafe fn try_unlock(prot_addr: usize) -> Result<Self, ProtError> {
            unsafe { try_unlock_config(prot_addr)? };
            Ok(Self {
                prot_addr,
                _not_send: PhantomData,
            })
        }

        /// Alias for [`ProtConfigGuard::try_unlock`] matching the
        /// `try_unlock_addr` naming convention of [`super::tc3xx::CpuEndinitGuard`].
        ///
        /// # Safety
        /// Same requirements as [`ProtConfigGuard::try_unlock`].
        #[inline]
        pub unsafe fn try_unlock_addr(prot_addr: usize) -> Result<Self, ProtError> {
            unsafe { Self::try_unlock(prot_addr) }
        }

        /// Return the `PROT` MMIO address managed by this guard.
        #[inline(always)]
        pub const fn prot_addr(&self) -> usize {
            self.prot_addr
        }
    }

    impl Drop for ProtConfigGuard {
        #[inline]
        fn drop(&mut self) {
            // SAFETY: `self.prot_addr` was validated by the caller when
            // constructing this guard via `ProtConfigGuard::unlock`,
            // `try_unlock`, or `try_unlock_addr`.
            unsafe { lock_run(self.prot_addr) };
        }
    }

    /// Execute closure `f` with `prot_addr` unlocked in [`ProtState::Config`],
    /// restoring [`ProtState::Run`] when `f` returns or unwinds.
    ///
    /// # Warning
    /// Does not verify `PROT.STATE` on read-back. Callers that need to detect
    /// denied transitions should use [`ProtConfigGuard::try_unlock`].
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
    /// current master must have permission to transition its state.
    #[deprecated(note = "use try_with_prot_config to verify PROT.STATE transitions")]
    #[allow(deprecated)]
    #[inline]
    pub unsafe fn with_prot_config<R>(prot_addr: usize, f: impl FnOnce() -> R) -> R {
        let _guard = unsafe { ProtConfigGuard::unlock(prot_addr) };
        f()
    }

    /// Execute closure `f` with `prot_addr` unlocked in [`ProtState::Config`],
    /// verifying `PROT.STATE` read-back and restoring [`ProtState::Run`] when
    /// `f` returns or unwinds.
    ///
    /// Returns `Err(ProtError::StateTransitionDenied { .. })` without invoking
    /// `f` if hardware refuses the transition.
    ///
    /// # Safety
    /// `prot_addr` must point to a valid TC4xx `PROT` MMIO register and the
    /// current master must have permission to transition its state.
    #[inline]
    pub unsafe fn try_with_prot_config<R>(
        prot_addr: usize,
        f: impl FnOnce() -> R,
    ) -> Result<R, ProtError> {
        let _guard = unsafe { ProtConfigGuard::try_unlock(prot_addr)? };
        Ok(f())
    }
}
