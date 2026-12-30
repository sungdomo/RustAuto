//! Typed watchdog control helpers for AURIX TC3xx (`SCU_WDT*`) and AURIX TC4xx (`WTU`).
//!
//! Safety-critical applications that keep watchdogs active can invoke the
//! servicing APIs directly without enabling the opt-in
//! `bringup-disable-watchdog` Cargo feature.

/// Clamp a raw secondary-core identifier to the valid AURIX secondary-core
/// range (`1..=5`).
///
/// Guarantees that secondary-core watchdog helpers never panic on an
/// out-of-range index and never target `CPU0`.
#[inline(always)]
pub const fn clamp_secondary_core_id(core_id: u32) -> u8 {
    if core_id < 1 {
        1
    } else if core_id > 5 {
        5
    } else {
        core_id as u8
    }
}

/// AURIX TC3xx SCU CPU and Safety Watchdog helpers.
pub mod tc3xx {
    use core::ptr::{read_volatile, write_volatile};

    use crate::dsync;
    use crate::endinit::tc3xx::{
        self as endinit, SCU_BASE, SCU_WDTCPU_STRIDE, SCU_WDTCPU0CON0, SCU_WDTSCON0,
        WDTCON0_LCK_MASK,
    };

    /// Safety Watchdog Control Register 1 (`SCU_WDTSCON1`, `0xF003_60F4`).
    pub const SCU_WDTSCON1: usize = SCU_BASE + 0x00F4;
    /// CPU0 Watchdog Control Register 1 (`SCU_WDTCPU0CON1`, `0xF003_6104`).
    pub const SCU_WDTCPU0CON1: usize = SCU_WDTCPU0CON0 + 0x04;
    /// `WDTCON1.DR` (Disable Request) bit mask (bit 3).
    pub const WDTCON1_DR_MASK: u32 = 1 << 3;

    /// Return the MMIO address of `SCU_WDTCPU<cpu>CON1` (`cpu` in `0..=5`).
    ///
    /// # Panics
    /// Panics if `cpu > 5`.
    #[inline(always)]
    pub const fn cpu_wdtcon1_addr(cpu: u8) -> usize {
        assert!(
            cpu <= endinit::MAX_CPU_INDEX,
            "TC3xx CPU index must be in 0..=5"
        );
        SCU_WDTCPU0CON1 + (cpu as usize) * SCU_WDTCPU_STRIDE
    }

    /// Disable the CPU watchdog for `cpu` (`0..=5`) by setting `WDTCPUxCON1.DR = 1`
    /// while CPU `ENDINIT` is unlocked.
    ///
    /// # Safety
    /// Disabling a hardware watchdog removes fault-timeout supervision for that
    /// core. Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn disable_cpu_watchdog(cpu: u8) {
        let con1 = cpu_wdtcon1_addr(cpu) as *mut u32;
        unsafe {
            endinit::with_cpu_endinit_unlocked(cpu, || {
                let val = read_volatile(con1);
                write_volatile(con1, val | WDTCON1_DR_MASK);
                dsync();
            });
        }
    }

    /// Disable the system-wide Safety Watchdog (`SCU_WDTSCON1.DR = 1`) while
    /// Safety `ENDINIT` is unlocked.
    ///
    /// # Safety
    /// Disabling the Safety Watchdog removes system-level watchdog supervision.
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn disable_safety_watchdog() {
        let con1 = SCU_WDTSCON1 as *mut u32;
        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                let val = read_volatile(con1);
                write_volatile(con1, val | WDTCON1_DR_MASK);
                dsync();
            });
        }
    }

    /// Disable both CPU0 and Safety watchdogs for initial Flash bring-up.
    ///
    /// # Safety
    /// Removes hardware watchdog supervision on TC3xx silicon. Intended for
    /// initial Flash bring-up or debug builds; ASIL production builds should
    /// service watchdogs instead.
    #[inline]
    pub unsafe fn disable_all_for_bringup() {
        unsafe {
            disable_cpu_watchdog(0);
            disable_safety_watchdog();
        }
    }

    /// Service a TC3xx watchdog (`SCU_WDT*CON0`) with a new 16-bit `reload` value
    /// (`REL` field in bits `[31:16]`), keeping `ENDINIT` locked.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC3xx `SCU_WDT*CON0` MMIO register and
    /// requires supervisor privilege.
    #[inline]
    pub unsafe fn service_watchdog(con0_addr: usize, reload: u16) {
        let ptr = con0_addr as *mut u32;
        unsafe {
            let con0 = read_volatile(ptr);
            write_volatile(ptr, endinit::encode_password_access(con0));
            dsync();
            let pw_word = (con0 & endinit::WDTCON0_PW_MASK) ^ endinit::WDTCON0_PW_INVERT_MASK;
            let modify = ((reload as u32) << 16)
                | pw_word
                | WDTCON0_LCK_MASK
                | endinit::WDTCON0_ENDINIT_MASK;
            write_volatile(ptr, modify);
            dsync();
        }
    }

    /// Service the CPU watchdog for `cpu` (`0..=5`) with `reload`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn service_cpu_watchdog(cpu: u8, reload: u16) {
        unsafe { service_watchdog(endinit::cpu_wdtcon0_addr(cpu), reload) }
    }

    /// Service the Safety Watchdog (`SCU_WDTSCON0`) with `reload`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn service_safety_watchdog(reload: u16) {
        unsafe { service_watchdog(SCU_WDTSCON0, reload) }
    }
}

/// AURIX TC4xx (TC1.8) Watchdog Timer Unit (`WTU`) helpers.
pub mod tc4xx {
    use core::ptr::{read_volatile, write_volatile};

    use crate::dsync;
    use crate::endinit::tc4xx::{self as prot, ProtError, WTU_PROTSE};

    /// Base address of the AURIX TC4xx Watchdog Timer Unit (`WTU`).
    pub const WTU_BASE: usize = 0xF003_2000;
    /// Security/Safety Watchdog Control Register 0 (`WTU_WDTSEC_CON0`).
    pub const WTU_WDTSEC_CON0: usize = WTU_BASE + 0x0010;
    /// Security/Safety Watchdog Control Register 1 (`WTU_WDTSEC_CON1`).
    pub const WTU_WDTSEC_CON1: usize = WTU_BASE + 0x0014;
    /// CPU0 Watchdog Control Register 0 (`WTU_WDTCPU0_CON0`).
    pub const WTU_WDTCPU0_CON0: usize = WTU_BASE + 0x0020;
    /// CPU0 Watchdog Control Register 1 (`WTU_WDTCPU0_CON1`).
    pub const WTU_WDTCPU0_CON1: usize = WTU_BASE + 0x0024;
    /// Byte stride between consecutive `WTU_WDTCPUx` blocks (`0x10`).
    pub const WTU_WDTCPU_STRIDE: usize = 0x10;
    /// `WDTCON1.DR` (Disable Request) bit mask (bit 3).
    pub const WDTCON1_DR_MASK: u32 = 1 << 3;

    /// Return the MMIO address of `WTU_WDTCPU<cpu>_CON0` (`cpu` in `0..=5`).
    ///
    /// # Panics
    /// Panics if `cpu > 5`.
    #[inline(always)]
    pub const fn cpu_wdtcon0_addr(cpu: u8) -> usize {
        assert!(cpu <= 5, "TC4xx CPU index must be in 0..=5");
        WTU_WDTCPU0_CON0 + (cpu as usize) * WTU_WDTCPU_STRIDE
    }

    /// Return the MMIO address of `WTU_WDTCPU<cpu>_CON1` (`cpu` in `0..=5`).
    ///
    /// # Panics
    /// Panics if `cpu > 5`.
    #[inline(always)]
    pub const fn cpu_wdtcon1_addr(cpu: u8) -> usize {
        assert!(cpu <= 5, "TC4xx CPU index must be in 0..=5");
        WTU_WDTCPU0_CON1 + (cpu as usize) * WTU_WDTCPU_STRIDE
    }

    /// Disable the TC4xx CPU watchdog for `cpu` (`0..=5`) by setting
    /// `WTU_WDTCPUx_CON1.DR = 1` under `WTU_PROTSE` `CONFIG` state, returning
    /// an error if hardware denies the `PROT` transition.
    ///
    /// # Safety
    /// Disabling a hardware watchdog removes fault-timeout supervision for that
    /// core. Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn try_disable_cpu_watchdog(cpu: u8) -> Result<(), ProtError> {
        let con1 = cpu_wdtcon1_addr(cpu) as *mut u32;
        unsafe {
            prot::try_with_prot_config(WTU_PROTSE, || {
                let val = read_volatile(con1);
                write_volatile(con1, val | WDTCON1_DR_MASK);
                dsync();
            })
        }
    }

    /// Disable the TC4xx CPU watchdog for `cpu` (`0..=5`) by setting
    /// `WTU_WDTCPUx_CON1.DR = 1` under `WTU_PROTSE` `CONFIG` state.
    ///
    /// Silently ignores denied `WTU_PROTSE` transitions; prefer
    /// [`try_disable_cpu_watchdog`] when error detection is required.
    ///
    /// # Safety
    /// Disabling a hardware watchdog removes fault-timeout supervision for that
    /// core. Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn disable_cpu_watchdog(cpu: u8) {
        let _ = unsafe { try_disable_cpu_watchdog(cpu) };
    }

    /// Disable the TC4xx Security/Safety Watchdog (`WTU_WDTSEC_CON1.DR = 1`)
    /// under `WTU_PROTSE` `CONFIG` state, returning an error if hardware denies
    /// the `PROT` transition.
    ///
    /// # Safety
    /// Disabling the Security/Safety Watchdog removes system-level supervision.
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn try_disable_security_watchdog() -> Result<(), ProtError> {
        let con1 = WTU_WDTSEC_CON1 as *mut u32;
        unsafe {
            prot::try_with_prot_config(WTU_PROTSE, || {
                let val = read_volatile(con1);
                write_volatile(con1, val | WDTCON1_DR_MASK);
                dsync();
            })
        }
    }

    /// Disable the TC4xx Security/Safety Watchdog (`WTU_WDTSEC_CON1.DR = 1`)
    /// under `WTU_PROTSE` `CONFIG` state.
    ///
    /// Silently ignores denied `WTU_PROTSE` transitions; prefer
    /// [`try_disable_security_watchdog`] when error detection is required.
    ///
    /// # Safety
    /// Disabling the Security/Safety Watchdog removes system-level supervision.
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn disable_security_watchdog() {
        let _ = unsafe { try_disable_security_watchdog() };
    }

    /// Disable both CPU0 and Security/Safety watchdogs for TC4xx Flash bring-up,
    /// returning an error if hardware denies either `WTU_PROTSE` transition.
    ///
    /// # Safety
    /// Removes hardware watchdog supervision on TC4xx silicon. Intended for
    /// initial Flash bring-up or debug builds; ASIL production builds should
    /// service watchdogs instead.
    #[inline]
    pub unsafe fn try_disable_all_for_bringup() -> Result<(), ProtError> {
        unsafe {
            try_disable_cpu_watchdog(0)?;
            try_disable_security_watchdog()?;
        }
        Ok(())
    }

    /// Disable both CPU0 and Security/Safety watchdogs for TC4xx Flash bring-up.
    ///
    /// # Safety
    /// Removes hardware watchdog supervision on TC4xx silicon. Intended for
    /// initial Flash bring-up or debug builds; ASIL production builds should
    /// service watchdogs instead.
    #[inline]
    pub unsafe fn disable_all_for_bringup() {
        unsafe {
            disable_cpu_watchdog(0);
            disable_security_watchdog();
        }
    }

    /// Service a TC4xx WTU watchdog (`WTU_WDT*_CON0`) by writing a new 16-bit
    /// `reload` value into bits `[31:16]`, returning an error if hardware
    /// denies the `WTU_PROTSE` transition.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC4xx `WTU_WDT*_CON0` register and
    /// requires privilege to access `WTU`.
    #[inline]
    pub unsafe fn try_service_watchdog(con0_addr: usize, reload: u16) -> Result<(), ProtError> {
        let ptr = con0_addr as *mut u32;
        unsafe {
            prot::try_with_prot_config(WTU_PROTSE, || {
                let con0 = read_volatile(ptr);
                let next = (con0 & 0x0000_FFFF) | ((reload as u32) << 16);
                write_volatile(ptr, next);
                dsync();
            })
        }
    }

    /// Service a TC4xx WTU watchdog (`WTU_WDT*_CON0`) by writing a new 16-bit
    /// `reload` value into bits `[31:16]`.
    ///
    /// Silently ignores denied `WTU_PROTSE` transitions; prefer
    /// [`try_service_watchdog`] when error detection is required.
    ///
    /// # Safety
    /// `con0_addr` must point to a valid TC4xx `WTU_WDT*_CON0` register and
    /// requires privilege to access `WTU`.
    #[inline]
    pub unsafe fn service_watchdog(con0_addr: usize, reload: u16) {
        let _ = unsafe { try_service_watchdog(con0_addr, reload) };
    }

    /// Service the TC4xx CPU watchdog for `cpu` (`0..=5`) with `reload`,
    /// returning an error if hardware denies the `WTU_PROTSE` transition.
    ///
    /// # Safety
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn try_service_cpu_watchdog(cpu: u8, reload: u16) -> Result<(), ProtError> {
        unsafe { try_service_watchdog(cpu_wdtcon0_addr(cpu), reload) }
    }

    /// Service the TC4xx CPU watchdog for `cpu` (`0..=5`) with `reload`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn service_cpu_watchdog(cpu: u8, reload: u16) {
        unsafe { service_watchdog(cpu_wdtcon0_addr(cpu), reload) }
    }

    /// Service the TC4xx Security/Safety Watchdog (`WTU_WDTSEC_CON0`) with
    /// `reload`, returning an error if hardware denies the `WTU_PROTSE`
    /// transition.
    ///
    /// # Safety
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn try_service_security_watchdog(reload: u16) -> Result<(), ProtError> {
        unsafe { try_service_watchdog(WTU_WDTSEC_CON0, reload) }
    }

    /// Service the TC4xx Security/Safety Watchdog (`WTU_WDTSEC_CON0`) with `reload`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and privilege to access `WTU`.
    #[inline]
    pub unsafe fn service_security_watchdog(reload: u16) {
        unsafe { service_watchdog(WTU_WDTSEC_CON0, reload) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_secondary_core_id_clamps_to_1_through_5() {
        assert_eq!(clamp_secondary_core_id(0), 1);
        assert_eq!(clamp_secondary_core_id(1), 1);
        assert_eq!(clamp_secondary_core_id(2), 2);
        assert_eq!(clamp_secondary_core_id(3), 3);
        assert_eq!(clamp_secondary_core_id(4), 4);
        assert_eq!(clamp_secondary_core_id(5), 5);
        assert_eq!(clamp_secondary_core_id(6), 5);
        assert_eq!(clamp_secondary_core_id(u32::MAX), 5);
    }

    #[test]
    fn tc3xx_and_tc4xx_secondary_cpu_wdt_addresses() {
        for core_id in 1u32..=5 {
            let cpu = clamp_secondary_core_id(core_id);
            assert_eq!(
                tc3xx::cpu_wdtcon1_addr(cpu),
                tc3xx::SCU_WDTCPU0CON1 + (cpu as usize) * 0x0C
            );
            assert_eq!(
                tc4xx::cpu_wdtcon0_addr(cpu),
                tc4xx::WTU_WDTCPU0_CON0 + (cpu as usize) * tc4xx::WTU_WDTCPU_STRIDE
            );
            assert_eq!(
                tc4xx::cpu_wdtcon1_addr(cpu),
                tc4xx::WTU_WDTCPU0_CON1 + (cpu as usize) * tc4xx::WTU_WDTCPU_STRIDE
            );
        }
        // Clamped out-of-range inputs map to valid CPU1/CPU5 addresses without panicking.
        assert_eq!(
            tc3xx::cpu_wdtcon1_addr(clamp_secondary_core_id(0)),
            tc3xx::cpu_wdtcon1_addr(1)
        );
        assert_eq!(
            tc4xx::cpu_wdtcon1_addr(clamp_secondary_core_id(99)),
            tc4xx::cpu_wdtcon1_addr(5)
        );
    }
}
