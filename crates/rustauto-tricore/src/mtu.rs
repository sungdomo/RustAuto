//! Typed Memory Test Unit (`MTU`) SRAM ECC initialization and MBIST helpers for
//! Infineon AURIX TC3xx and TC4xx (`DSPR`, `PSPR`, and `DLMU`).

use core::ptr::{read_volatile, write_volatile};

use crate::dsync;

/// Error returned during MTU clock enablement, SRAM ECC initialization, or MBIST.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MtuError {
    /// Selected SRAM Support Hardware (SSH) index is out of range.
    InvalidSshIndex,
    /// `MTU_CLC.DISS` did not clear within the configured polling budget.
    ClockEnableTimeout,
    /// `MC_MSTATUS.DONE` did not assert within the configured polling budget.
    MbistTimeout,
    /// Hardware MBIST reported a memory fault with the captured `MC_MSTATUS` value.
    MbistFault(u16),
    /// Hardware denied the register-protection unlock (`ENDINIT` timeout or `PROT` state transition denied).
    ProtectionDenied,
}

/// Decoded MBIST completion status from an SSH `MC_MSTATUS` register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbistStatus {
    /// `MC_MSTATUS.DONE` (bit 0): test or ECC initialization completed.
    pub done: bool,
    /// `MC_MSTATUS.FAIL` (bit 1): uncorrectable/test failure detected.
    pub fail: bool,
    /// `MC_MSTATUS.FDA` (bit 2): fail dump available.
    pub fail_dump_available: bool,
    /// `MC_MSTATUS.SFAIL` (bit 3): secondary fail flag.
    pub secondary_fail: bool,
    /// Raw 16-bit `MC_MSTATUS` register value.
    pub raw: u16,
}

impl MbistStatus {
    /// Decode a raw 16-bit `MC_MSTATUS` register value.
    #[inline(always)]
    pub const fn from_raw(raw: u16) -> Self {
        Self {
            done: (raw & MSTATUS_DONE) != 0,
            fail: (raw & MSTATUS_FAIL) != 0,
            fail_dump_available: (raw & MSTATUS_FDA) != 0,
            secondary_fail: (raw & MSTATUS_SFAIL) != 0,
            raw,
        }
    }
}

/// `MTU_CLC.DISR` (Disable Request, bit 0).
pub const CLC_DISR_MASK: u32 = 1 << 0;
/// `MTU_CLC.DISS` (Disable Status, bit 1: `0` = enabled).
pub const CLC_DISS_MASK: u32 = 1 << 1;

/// `MC_MCONTROL.START` (bit 0): start MBIST or SRAM ECC auto-initialization.
pub const MCONTROL_START: u16 = 1 << 0;
/// `MC_MCONTROL.RESUME` (bit 1): resume paused MBIST.
pub const MCONTROL_RESUME: u16 = 1 << 1;
/// `MC_MCONTROL.USERED` (bit 3): use redundancy during test.
pub const MCONTROL_USERED: u16 = 1 << 3;
/// `MC_MCONTROL.DINIT` (bit 4): data initialization (zero SRAM + valid ECC syndromes).
pub const MCONTROL_DINIT: u16 = 1 << 4;
/// `MC_MCONTROL.RCILDE` (bit 5): clear ECCD / error tracking registers on init.
pub const MCONTROL_RCILDE: u16 = 1 << 5;
/// `MC_MCONTROL.FAILDMP` (bit 9): fail dump enable.
pub const MCONTROL_FAILDMP: u16 = 1 << 9;

/// `MC_MSTATUS.DONE` (bit 0): operation finished.
pub const MSTATUS_DONE: u16 = 1 << 0;
/// `MC_MSTATUS.FAIL` (bit 1): failure detected.
pub const MSTATUS_FAIL: u16 = 1 << 1;
/// `MC_MSTATUS.FDA` (bit 2): fail dump available.
pub const MSTATUS_FDA: u16 = 1 << 2;
/// `MC_MSTATUS.SFAIL` (bit 3): secondary fail flag.
pub const MSTATUS_SFAIL: u16 = 1 << 3;

/// Default polling iteration budget for MTU clock enable and SRAM ECC/MBIST completion.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 1_000_000;

/// Encode `MC_MCONTROL` for hardware SRAM ECC auto-initialization (`DINIT | RCILDE | START`).
#[inline(always)]
pub const fn encode_ecc_init_mcontrol() -> u16 {
    MCONTROL_START | MCONTROL_DINIT | MCONTROL_RCILDE
}

/// Zero-initialize a 4-byte aligned SRAM address range `[start, end)` in software
/// to establish valid ECC syndromes without invoking the MTU.
///
/// # Safety
/// `start` and `end` must be 4-byte aligned pointers within a single writable
/// SRAM region (`start <= end`) that does not overlap the active stack or CSA.
#[inline]
pub unsafe fn zero_sram_range_ecc(mut start: *mut u32, end: *mut u32) {
    while start < end {
        unsafe {
            write_volatile(start, 0);
            start = start.wrapping_add(1);
        }
    }
    dsync();
}

struct MtuRegs {
    clc: usize,
    memtest0: usize,
    mc_base: usize,
    mc_stride: usize,
    max_ssh_index: u8,
    mc_offset_config0: usize,
    mc_offset_config1: usize,
    mc_offset_mcontrol: usize,
    mc_offset_mstatus: usize,
}

impl MtuRegs {
    #[inline(always)]
    const fn mc_base_addr(&self, ssh_index: u8) -> Result<usize, MtuError> {
        if ssh_index > self.max_ssh_index {
            return Err(MtuError::InvalidSshIndex);
        }
        Ok(self.mc_base + (ssh_index as usize) * self.mc_stride)
    }

    #[inline(always)]
    const fn memtest_reg_and_mask(&self, ssh_index: u8) -> Result<(usize, u32), MtuError> {
        if ssh_index > self.max_ssh_index {
            return Err(MtuError::InvalidSshIndex);
        }
        let bank = (ssh_index / 32) as usize;
        let bit = (ssh_index % 32) as u32;
        Ok((self.memtest0 + bank * 4, 1u32 << bit))
    }

    #[inline]
    unsafe fn enable_mtu_clock(
        &self,
        timeout_loops: u32,
        with_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<(), MtuError> {
        let clc = self.clc as *mut u32;
        unsafe {
            with_unlocked(&mut || {
                write_volatile(clc, 0);
                dsync();
            })?;
            let mut remaining = timeout_loops;
            while (read_volatile(clc) & CLC_DISS_MASK) != 0 {
                if remaining == 0 {
                    return Err(MtuError::ClockEnableTimeout);
                }
                remaining -= 1;
                core::hint::spin_loop();
            }
        }
        Ok(())
    }

    #[inline]
    unsafe fn run_ssh_op(
        &self,
        ssh_index: u8,
        config: Option<(u16, u16)>,
        mcontrol_val: u16,
        timeout_loops: u32,
        with_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<MbistStatus, MtuError> {
        let mc_base = self.mc_base_addr(ssh_index)?;
        let (memtest_addr, memtest_mask) = self.memtest_reg_and_mask(ssh_index)?;
        let memtest = memtest_addr as *mut u32;
        let cfg0 = (mc_base + self.mc_offset_config0) as *mut u16;
        let cfg1 = (mc_base + self.mc_offset_config1) as *mut u16;
        let mcontrol = (mc_base + self.mc_offset_mcontrol) as *mut u16;
        let mstatus = (mc_base + self.mc_offset_mstatus) as *const u16;

        unsafe {
            with_unlocked(&mut || {
                let cur = read_volatile(memtest);
                write_volatile(memtest, cur | memtest_mask);
                dsync();
                if let Some((config0, config1)) = config {
                    write_volatile(cfg0, config0);
                    write_volatile(cfg1, config1);
                }
                write_volatile(mcontrol, mcontrol_val);
                dsync();
            })?;

            let mut remaining = timeout_loops;
            let mut raw = read_volatile(mstatus);
            while (raw & MSTATUS_DONE) == 0 {
                if remaining == 0 {
                    let _ = with_unlocked(&mut || {
                        let cur = read_volatile(memtest);
                        write_volatile(memtest, cur & !memtest_mask);
                        dsync();
                    });
                    return Err(MtuError::MbistTimeout);
                }
                remaining -= 1;
                core::hint::spin_loop();
                raw = read_volatile(mstatus);
            }

            with_unlocked(&mut || {
                write_volatile(mcontrol, 0);
                let cur = read_volatile(memtest);
                write_volatile(memtest, cur & !memtest_mask);
                dsync();
            })?;

            let decoded = MbistStatus::from_raw(raw);
            if decoded.fail {
                return Err(MtuError::MbistFault(raw));
            }
            Ok(decoded)
        }
    }

    #[inline]
    unsafe fn init_sram_ecc(
        &self,
        ssh_index: u8,
        timeout_loops: u32,
        with_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<(), MtuError> {
        unsafe {
            self.run_ssh_op(
                ssh_index,
                None,
                encode_ecc_init_mcontrol(),
                timeout_loops,
                with_unlocked,
            )
        }
        .map(|_| ())
    }

    #[inline]
    unsafe fn run_mbist(
        &self,
        ssh_index: u8,
        config0: u16,
        config1: u16,
        timeout_loops: u32,
        with_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<MbistStatus, MtuError> {
        unsafe {
            self.run_ssh_op(
                ssh_index,
                Some((config0, config1)),
                MCONTROL_START,
                timeout_loops,
                with_unlocked,
            )
        }
    }

    #[inline]
    unsafe fn init_core0_srams_ecc(
        &self,
        pspr_ssh: u8,
        dlmu_ssh: u8,
        timeout_loops: u32,
        with_clock_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
        with_safety_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<(), MtuError> {
        unsafe {
            self.enable_mtu_clock(timeout_loops, with_clock_unlocked)?;
            self.init_sram_ecc(pspr_ssh, timeout_loops, &with_safety_unlocked)?;
            self.init_sram_ecc(dlmu_ssh, timeout_loops, &with_safety_unlocked)?;
        }
        Ok(())
    }
}

/// AURIX TC3xx (`TC1.6.2`) Memory Test Unit (`MTU`) helpers.
pub mod tc3xx {
    use super::{MbistStatus, MtuError, MtuRegs};
    use crate::endinit::tc3xx as endinit;

    /// Base address of AURIX TC3xx `MTU` (`0xF006_0000`).
    pub const MTU_BASE: usize = 0xF006_0000;
    /// `MTU_CLC` Clock Control Register (`0xF006_0000`).
    pub const MTU_CLC: usize = MTU_BASE;
    /// `MTU_MEMTEST0` Memory Test Enable Register 0 (`0xF006_0010`, SSH 0..31).
    pub const MTU_MEMTEST0: usize = MTU_BASE + 0x0010;
    /// `MTU_MEMDONE0` Memory Test Done Register 0 (`0xF006_0020`, SSH 0..31).
    pub const MTU_MEMDONE0: usize = MTU_BASE + 0x0020;

    /// Base address of TC3xx SSH Memory Controller registers (`MC0`, `0xF006_1000`).
    pub const MC_BASE: usize = 0xF006_1000;
    /// Byte stride between consecutive `MC<n>` register blocks (`0x0100`).
    pub const MC_STRIDE: usize = 0x0100;
    /// Maximum supported SSH index on TC39x (`0..=95`, 3x 32-bit `MEMTEST` banks).
    pub const MAX_SSH_INDEX: u8 = 95;

    /// Offset of `MC_CONFIG0` within an `MC<n>` block (`+0x00`).
    pub const MC_OFFSET_CONFIG0: usize = 0x00;
    /// Offset of `MC_CONFIG1` within an `MC<n>` block (`+0x02`).
    pub const MC_OFFSET_CONFIG1: usize = 0x02;
    /// Offset of `MC_MCONTROL` within an `MC<n>` block (`+0x04`).
    pub const MC_OFFSET_MCONTROL: usize = 0x04;
    /// Offset of `MC_MSTATUS` within an `MC<n>` block (`+0x06`).
    pub const MC_OFFSET_MSTATUS: usize = 0x06;
    /// Offset of `MC_RANGE` within an `MC<n>` block (`+0x08`).
    pub const MC_OFFSET_RANGE: usize = 0x08;
    /// Offset of `MC_ECCS` within an `MC<n>` block (`+0x10`).
    pub const MC_OFFSET_ECCS: usize = 0x10;
    /// Offset of `MC_ECCD` within an `MC<n>` block (`+0x12`).
    pub const MC_OFFSET_ECCD: usize = 0x12;

    const REGS: MtuRegs = MtuRegs {
        clc: MTU_CLC,
        memtest0: MTU_MEMTEST0,
        mc_base: MC_BASE,
        mc_stride: MC_STRIDE,
        max_ssh_index: MAX_SSH_INDEX,
        mc_offset_config0: MC_OFFSET_CONFIG0,
        mc_offset_config1: MC_OFFSET_CONFIG1,
        mc_offset_mcontrol: MC_OFFSET_MCONTROL,
        mc_offset_mstatus: MC_OFFSET_MSTATUS,
    };

    /// Well-known TC3xx SSH indices for Core 0 local memories.
    pub mod ssh {
        /// CPU0 Data Scratchpad RAM (`DSPR0`, SSH 0).
        pub const CPU0_DSPR: u8 = 0;
        /// CPU0 Program Scratchpad RAM (`PSPR0`, SSH 2).
        pub const CPU0_PSPR: u8 = 2;
        /// CPU0 Distributed LMU (`DLMU0`, SSH 4).
        pub const CPU0_DLMU: u8 = 4;
    }

    /// Return the MMIO base address of `MC<ssh_index>`.
    #[inline(always)]
    pub const fn mc_base_addr(ssh_index: u8) -> Result<usize, MtuError> {
        REGS.mc_base_addr(ssh_index)
    }

    /// Return `(memtest_addr, bit_mask)` for `ssh_index`.
    #[inline(always)]
    pub const fn memtest_reg_and_mask(ssh_index: u8) -> Result<(usize, u32), MtuError> {
        REGS.memtest_reg_and_mask(ssh_index)
    }

    /// Enable the TC3xx MTU module clock (`MTU_CLC.DISR = 0`) under the calling
    /// core's CPU `ENDINIT`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn enable_mtu_clock(timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            let cpu = endinit::current_cpu_id();
            REGS.enable_mtu_clock(timeout_loops, |f| {
                endinit::try_with_cpu_endinit_unlocked(cpu, f)
                    .map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Run hardware SRAM ECC auto-initialization (`DINIT`) on `ssh_index`.
    ///
    /// # Safety
    /// Requires TC3xx silicon, supervisor privilege, and an enabled MTU clock.
    /// Destroys all contents of the targeted SRAM; must never target an SRAM
    /// holding the currently executing code, stack, or CSA.
    #[inline]
    pub unsafe fn init_sram_ecc(ssh_index: u8, timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            REGS.init_sram_ecc(ssh_index, timeout_loops, |f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Execute an MBIST test on `ssh_index` using `config0` and `config1`.
    ///
    /// # Safety
    /// Requires TC3xx silicon, supervisor privilege, and an enabled MTU clock.
    /// Destructive MBIST algorithms overwrite the targeted SRAM; must not target
    /// active stack, CSA, or executing code memory.
    #[inline]
    pub unsafe fn run_mbist(
        ssh_index: u8,
        config0: u16,
        config1: u16,
        timeout_loops: u32,
    ) -> Result<MbistStatus, MtuError> {
        unsafe {
            REGS.run_mbist(ssh_index, config0, config1, timeout_loops, |f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Initialize ECC on CPU0 `PSPR0` and `DLMU0` (excluding active `DSPR0`
    /// stack/CSA) after enabling the MTU clock.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. Intended for early Flash
    /// boot before `.data`/`.bss` copy/clear tables populate `PSPR0` and `DLMU0`.
    #[inline]
    pub unsafe fn init_core0_srams_ecc(timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            let cpu = endinit::current_cpu_id();
            REGS.init_core0_srams_ecc(
                ssh::CPU0_PSPR,
                ssh::CPU0_DLMU,
                timeout_loops,
                |f| {
                    endinit::try_with_cpu_endinit_unlocked(cpu, f)
                        .map_err(|_| MtuError::ProtectionDenied)
                },
                |f| {
                    endinit::try_with_safety_endinit_unlocked(f)
                        .map_err(|_| MtuError::ProtectionDenied)
                },
            )
        }
    }
}

/// AURIX TC4xx (`TC1.8`) Memory Test Unit (`MTU`) helpers using `PROT`.
pub mod tc4xx {
    use super::{MbistStatus, MtuError, MtuRegs};
    use crate::endinit::tc4xx as prot;

    /// Base address of AURIX TC4xx `MTU` (`0xF006_2000`).
    pub const MTU_BASE: usize = 0xF006_2000;
    /// `MTU_CLC` Clock Control Register (`0xF006_2000`).
    pub const MTU_CLC: usize = MTU_BASE;
    /// `MTU_MEMTEST0` Memory Test Enable Register 0 (`0xF006_2010`).
    pub const MTU_MEMTEST0: usize = MTU_BASE + 0x0010;
    /// `MTU_PROTSE` register (`0xF006_201C`).
    pub const MTU_PROTSE: usize = MTU_BASE + 0x001C;

    /// Base address of TC4xx SSH Memory Controller registers (`MC0`, `0xF006_3000`).
    pub const MC_BASE: usize = 0xF006_3000;
    /// Byte stride between consecutive `MC<n>` register blocks (`0x0100`).
    pub const MC_STRIDE: usize = 0x0100;
    /// Maximum supported SSH index (`0..=95`).
    pub const MAX_SSH_INDEX: u8 = 95;

    /// Offset of `MC_CONFIG0` within an `MC<n>` block (`+0x00`).
    pub const MC_OFFSET_CONFIG0: usize = 0x00;
    /// Offset of `MC_CONFIG1` within an `MC<n>` block (`+0x02`).
    pub const MC_OFFSET_CONFIG1: usize = 0x02;
    /// Offset of `MC_MCONTROL` within an `MC<n>` block (`+0x04`).
    pub const MC_OFFSET_MCONTROL: usize = 0x04;
    /// Offset of `MC_MSTATUS` within an `MC<n>` block (`+0x06`).
    pub const MC_OFFSET_MSTATUS: usize = 0x06;

    const REGS: MtuRegs = MtuRegs {
        clc: MTU_CLC,
        memtest0: MTU_MEMTEST0,
        mc_base: MC_BASE,
        mc_stride: MC_STRIDE,
        max_ssh_index: MAX_SSH_INDEX,
        mc_offset_config0: MC_OFFSET_CONFIG0,
        mc_offset_config1: MC_OFFSET_CONFIG1,
        mc_offset_mcontrol: MC_OFFSET_MCONTROL,
        mc_offset_mstatus: MC_OFFSET_MSTATUS,
    };

    /// Well-known TC4xx SSH indices for Core 0 local memories.
    pub mod ssh {
        /// CPU0 Data Scratchpad RAM (`DSPR0`, SSH 0).
        pub const CPU0_DSPR: u8 = 0;
        /// CPU0 Program Scratchpad RAM (`PSPR0`, SSH 2).
        pub const CPU0_PSPR: u8 = 2;
        /// CPU0 Distributed LMU (`DLMU0`, SSH 4).
        pub const CPU0_DLMU: u8 = 4;
    }

    /// Return the MMIO base address of `MC<ssh_index>`.
    #[inline(always)]
    pub const fn mc_base_addr(ssh_index: u8) -> Result<usize, MtuError> {
        REGS.mc_base_addr(ssh_index)
    }

    /// Return `(memtest_addr, bit_mask)` for `ssh_index`.
    #[inline(always)]
    pub const fn memtest_reg_and_mask(ssh_index: u8) -> Result<(usize, u32), MtuError> {
        REGS.memtest_reg_and_mask(ssh_index)
    }

    /// Enable the TC4xx MTU module clock (`MTU_CLC.DISR = 0`) under `MTU_PROTSE`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `MTU_PROTSE`.
    #[inline]
    pub unsafe fn enable_mtu_clock(timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            REGS.enable_mtu_clock(timeout_loops, |f| {
                prot::try_with_prot_config(MTU_PROTSE, f).map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Run hardware SRAM ECC auto-initialization (`DINIT`) on `ssh_index`.
    ///
    /// # Safety
    /// Requires TC4xx silicon, bus-master permission on `MTU_PROTSE`, and an
    /// enabled MTU clock. Destroys all contents of the targeted SRAM.
    #[inline]
    pub unsafe fn init_sram_ecc(ssh_index: u8, timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            REGS.init_sram_ecc(ssh_index, timeout_loops, |f| {
                prot::try_with_prot_config(MTU_PROTSE, f).map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Execute an MBIST test on `ssh_index` using `config0` and `config1`.
    ///
    /// # Safety
    /// Requires TC4xx silicon, bus-master permission on `MTU_PROTSE`, and an
    /// enabled MTU clock. Destructive MBIST algorithms overwrite the targeted SRAM.
    #[inline]
    pub unsafe fn run_mbist(
        ssh_index: u8,
        config0: u16,
        config1: u16,
        timeout_loops: u32,
    ) -> Result<MbistStatus, MtuError> {
        unsafe {
            REGS.run_mbist(ssh_index, config0, config1, timeout_loops, |f| {
                prot::try_with_prot_config(MTU_PROTSE, f).map_err(|_| MtuError::ProtectionDenied)
            })
        }
    }

    /// Initialize ECC on CPU0 `PSPR0` and `DLMU0` (excluding active `DSPR0`
    /// stack/CSA) after enabling the MTU clock.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `MTU_PROTSE`.
    #[inline]
    pub unsafe fn init_core0_srams_ecc(timeout_loops: u32) -> Result<(), MtuError> {
        unsafe {
            REGS.init_core0_srams_ecc(
                ssh::CPU0_PSPR,
                ssh::CPU0_DLMU,
                timeout_loops,
                |f| {
                    prot::try_with_prot_config(MTU_PROTSE, f)
                        .map_err(|_| MtuError::ProtectionDenied)
                },
                |f| {
                    prot::try_with_prot_config(MTU_PROTSE, f)
                        .map_err(|_| MtuError::ProtectionDenied)
                },
            )
        }
    }
}
