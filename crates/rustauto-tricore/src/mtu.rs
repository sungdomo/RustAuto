//! Typed Memory Test Unit (`MTU`) SRAM ECC initialization and MBIST helpers for
//! Infineon AURIX TC3xx and TC4xx (`DSPR`, `PSPR`, and `DLMU`).

use core::ptr::{read_volatile, write_volatile};

use crate::dsync;
use crate::smp::MASK_ALL_CORES;

/// Maximum number of SRAM SSH instances initialized by [`collect_multicore_ecc_sshs`]:
/// `CPU0` (`PSPR0`, `DLMU0`, excluding active `DSPR0`) plus `CPU1..CPU5`
/// (`DSPRn`, `PSPRn`, `DLMUn` each) = `2 + 5 * 3 = 17`.
pub const MAX_MULTICORE_ECC_SSHS: usize = 17;

/// Compute the ordered list of MTU SSH indices to ECC-initialize for the cores
/// selected by `core_mask` (bits `0..=5` for `CPU0..CPU5`).
///
/// For `CPU0`, only `PSPR0` and `DLMU0` are included — `DSPR0` is always
/// excluded so the active boot stack and CSA on `CPU0` are never overwritten.
/// For each selected secondary core `CPU1..CPU5`, `DSPRn`, `PSPRn`, and `DLMUn`
/// are included so all secondary RAM has valid ECC syndromes before `CPU0`
/// runs `__copy_table` / `__clear_table` and releases secondary cores.
///
/// Returns `(ssh_buffer, count)` or `Err(MtuError::InvalidSshIndex)` if
/// `core_mask` sets any bit outside [`MASK_ALL_CORES`].
#[inline]
pub const fn collect_multicore_ecc_sshs(
    core_mask: u8,
) -> Result<([u8; MAX_MULTICORE_ECC_SSHS], usize), MtuError> {
    if (core_mask & !MASK_ALL_CORES) != 0 {
        return Err(MtuError::InvalidSshIndex);
    }
    let mut sshs = [0u8; MAX_MULTICORE_ECC_SSHS];
    let mut len = 0usize;

    if (core_mask & (1u8 << 0)) != 0 {
        // CPU0: exclude DSPR0 (SSH 0) to preserve active CPU0 stack and CSA.
        sshs[len] = tc3xx::ssh::CPU0_PSPR;
        len += 1;
        sshs[len] = tc3xx::ssh::CPU0_DLMU;
        len += 1;
    }

    let mut core = 1u8;
    while core <= 5 {
        if (core_mask & (1u8 << core)) != 0 {
            let base = core * 5;
            sshs[len] = base; // CPU<n>_DSPR
            len += 1;
            sshs[len] = base + 2; // CPU<n>_PSPR
            len += 1;
            sshs[len] = base + 4; // CPU<n>_DLMU
            len += 1;
        }
        core += 1;
    }

    Ok((sshs, len))
}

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

    #[inline]
    unsafe fn init_multicore_srams_ecc(
        &self,
        core_mask: u8,
        timeout_loops: u32,
        with_clock_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
        with_safety_unlocked: impl Fn(&mut dyn FnMut()) -> Result<(), MtuError>,
    ) -> Result<(), MtuError> {
        let (sshs, count) = collect_multicore_ecc_sshs(core_mask)?;
        if count == 0 {
            return Ok(());
        }
        unsafe {
            self.enable_mtu_clock(timeout_loops, with_clock_unlocked)?;
            let mut idx = 0usize;
            while idx < count {
                self.init_sram_ecc(sshs[idx], timeout_loops, &with_safety_unlocked)?;
                idx += 1;
            }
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

    /// Well-known TC3xx SSH indices for `CPU0..CPU5` local memories (`DSPR`, `PSPR`, `DLMU`).
    pub mod ssh {
        use crate::smp::CoreId;

        /// CPU0 Data Scratchpad RAM (`DSPR0`, SSH 0).
        pub const CPU0_DSPR: u8 = 0;
        /// CPU0 Program Scratchpad RAM (`PSPR0`, SSH 2).
        pub const CPU0_PSPR: u8 = 2;
        /// CPU0 Distributed LMU (`DLMU0`, SSH 4).
        pub const CPU0_DLMU: u8 = 4;

        /// CPU1 Data Scratchpad RAM (`DSPR1`, SSH 5).
        pub const CPU1_DSPR: u8 = 5;
        /// CPU1 Program Scratchpad RAM (`PSPR1`, SSH 7).
        pub const CPU1_PSPR: u8 = 7;
        /// CPU1 Distributed LMU (`DLMU1`, SSH 9).
        pub const CPU1_DLMU: u8 = 9;

        /// CPU2 Data Scratchpad RAM (`DSPR2`, SSH 10).
        pub const CPU2_DSPR: u8 = 10;
        /// CPU2 Program Scratchpad RAM (`PSPR2`, SSH 12).
        pub const CPU2_PSPR: u8 = 12;
        /// CPU2 Distributed LMU (`DLMU2`, SSH 14).
        pub const CPU2_DLMU: u8 = 14;

        /// CPU3 Data Scratchpad RAM (`DSPR3`, SSH 15).
        pub const CPU3_DSPR: u8 = 15;
        /// CPU3 Program Scratchpad RAM (`PSPR3`, SSH 17).
        pub const CPU3_PSPR: u8 = 17;
        /// CPU3 Distributed LMU (`DLMU3`, SSH 19).
        pub const CPU3_DLMU: u8 = 19;

        /// CPU4 Data Scratchpad RAM (`DSPR4`, SSH 20).
        pub const CPU4_DSPR: u8 = 20;
        /// CPU4 Program Scratchpad RAM (`PSPR4`, SSH 22).
        pub const CPU4_PSPR: u8 = 22;
        /// CPU4 Distributed LMU (`DLMU4`, SSH 24).
        pub const CPU4_DLMU: u8 = 24;

        /// CPU5 Data Scratchpad RAM (`DSPR5`, SSH 25).
        pub const CPU5_DSPR: u8 = 25;
        /// CPU5 Program Scratchpad RAM (`PSPR5`, SSH 27).
        pub const CPU5_PSPR: u8 = 27;
        /// CPU5 Distributed LMU (`DLMU5`, SSH 29).
        pub const CPU5_DLMU: u8 = 29;

        /// Return the TC3xx `DSPR` SSH index for `core`.
        #[inline(always)]
        pub const fn dspr(core: CoreId) -> u8 {
            (core as u8) * 5
        }

        /// Return the TC3xx `PSPR` SSH index for `core`.
        #[inline(always)]
        pub const fn pspr(core: CoreId) -> u8 {
            (core as u8) * 5 + 2
        }

        /// Return the TC3xx `DLMU` SSH index for `core`.
        #[inline(always)]
        pub const fn dlmu(core: CoreId) -> u8 {
            (core as u8) * 5 + 4
        }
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

    /// Initialize ECC across all cores selected in `core_mask` (bits `0..=5`
    /// for `CPU0..CPU5`) after enabling the MTU clock.
    ///
    /// For `CPU0`, initializes `PSPR0` and `DLMU0` only so the active `CPU0`
    /// stack and CSA in `DSPR0` are never overwritten. For each selected
    /// secondary core `CPU1..CPU5`, initializes `DSPRn`, `PSPRn`, and `DLMUn`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege on `CPU0`. Must run
    /// during early Flash boot before `__copy_table` / `__clear_table` populate
    /// secondary RAM and before any selected secondary core is released.
    #[inline]
    pub unsafe fn init_multicore_srams_ecc(
        core_mask: u8,
        timeout_loops: u32,
    ) -> Result<(), MtuError> {
        unsafe {
            let cpu = endinit::current_cpu_id();
            REGS.init_multicore_srams_ecc(
                core_mask,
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

    /// Well-known TC4xx SSH indices for `CPU0..CPU5` local memories (`DSPR`, `PSPR`, `DLMU`).
    pub mod ssh {
        use crate::smp::CoreId;

        /// CPU0 Data Scratchpad RAM (`DSPR0`, SSH 0).
        pub const CPU0_DSPR: u8 = 0;
        /// CPU0 Program Scratchpad RAM (`PSPR0`, SSH 2).
        pub const CPU0_PSPR: u8 = 2;
        /// CPU0 Distributed LMU (`DLMU0`, SSH 4).
        pub const CPU0_DLMU: u8 = 4;

        /// CPU1 Data Scratchpad RAM (`DSPR1`, SSH 5).
        pub const CPU1_DSPR: u8 = 5;
        /// CPU1 Program Scratchpad RAM (`PSPR1`, SSH 7).
        pub const CPU1_PSPR: u8 = 7;
        /// CPU1 Distributed LMU (`DLMU1`, SSH 9).
        pub const CPU1_DLMU: u8 = 9;

        /// CPU2 Data Scratchpad RAM (`DSPR2`, SSH 10).
        pub const CPU2_DSPR: u8 = 10;
        /// CPU2 Program Scratchpad RAM (`PSPR2`, SSH 12).
        pub const CPU2_PSPR: u8 = 12;
        /// CPU2 Distributed LMU (`DLMU2`, SSH 14).
        pub const CPU2_DLMU: u8 = 14;

        /// CPU3 Data Scratchpad RAM (`DSPR3`, SSH 15).
        pub const CPU3_DSPR: u8 = 15;
        /// CPU3 Program Scratchpad RAM (`PSPR3`, SSH 17).
        pub const CPU3_PSPR: u8 = 17;
        /// CPU3 Distributed LMU (`DLMU3`, SSH 19).
        pub const CPU3_DLMU: u8 = 19;

        /// CPU4 Data Scratchpad RAM (`DSPR4`, SSH 20).
        pub const CPU4_DSPR: u8 = 20;
        /// CPU4 Program Scratchpad RAM (`PSPR4`, SSH 22).
        pub const CPU4_PSPR: u8 = 22;
        /// CPU4 Distributed LMU (`DLMU4`, SSH 24).
        pub const CPU4_DLMU: u8 = 24;

        /// CPU5 Data Scratchpad RAM (`DSPR5`, SSH 25).
        pub const CPU5_DSPR: u8 = 25;
        /// CPU5 Program Scratchpad RAM (`PSPR5`, SSH 27).
        pub const CPU5_PSPR: u8 = 27;
        /// CPU5 Distributed LMU (`DLMU5`, SSH 29).
        pub const CPU5_DLMU: u8 = 29;

        /// Return the TC4xx `DSPR` SSH index for `core`.
        #[inline(always)]
        pub const fn dspr(core: CoreId) -> u8 {
            (core as u8) * 5
        }

        /// Return the TC4xx `PSPR` SSH index for `core`.
        #[inline(always)]
        pub const fn pspr(core: CoreId) -> u8 {
            (core as u8) * 5 + 2
        }

        /// Return the TC4xx `DLMU` SSH index for `core`.
        #[inline(always)]
        pub const fn dlmu(core: CoreId) -> u8 {
            (core as u8) * 5 + 4
        }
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

    /// Initialize ECC across all cores selected in `core_mask` (bits `0..=5`
    /// for `CPU0..CPU5`) after enabling the MTU clock under `MTU_PROTSE`.
    ///
    /// For `CPU0`, initializes `PSPR0` and `DLMU0` only so the active `CPU0`
    /// stack and CSA in `DSPR0` are never overwritten. For each selected
    /// secondary core `CPU1..CPU5`, initializes `DSPRn`, `PSPRn`, and `DLMUn`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `MTU_PROTSE`. Must
    /// run during early Flash boot before `__copy_table` / `__clear_table`
    /// populate secondary RAM and before any selected secondary core is released.
    #[inline]
    pub unsafe fn init_multicore_srams_ecc(
        core_mask: u8,
        timeout_loops: u32,
    ) -> Result<(), MtuError> {
        unsafe {
            REGS.init_multicore_srams_ecc(
                core_mask,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smp::{CoreId, MASK_CPU0, MASK_CPU1, MASK_CPU3};

    #[test]
    fn ssh_indices_cover_all_six_cores() {
        let cores = [
            CoreId::Cpu0,
            CoreId::Cpu1,
            CoreId::Cpu2,
            CoreId::Cpu3,
            CoreId::Cpu4,
            CoreId::Cpu5,
        ];
        for (idx, core) in cores.iter().enumerate() {
            let base = (idx as u8) * 5;
            assert_eq!(tc3xx::ssh::dspr(*core), base);
            assert_eq!(tc3xx::ssh::pspr(*core), base + 2);
            assert_eq!(tc3xx::ssh::dlmu(*core), base + 4);
            assert_eq!(tc4xx::ssh::dspr(*core), base);
            assert_eq!(tc4xx::ssh::pspr(*core), base + 2);
            assert_eq!(tc4xx::ssh::dlmu(*core), base + 4);
        }
        assert_eq!(tc3xx::ssh::CPU5_DSPR, 25);
        assert_eq!(tc3xx::ssh::CPU5_PSPR, 27);
        assert_eq!(tc3xx::ssh::CPU5_DLMU, 29);
        assert_eq!(tc4xx::ssh::CPU5_DSPR, 25);
        assert_eq!(tc4xx::ssh::CPU5_PSPR, 27);
        assert_eq!(tc4xx::ssh::CPU5_DLMU, 29);
    }

    #[test]
    fn multicore_ecc_plan_never_overwrites_cpu0_dspr() {
        let (buf, len) = collect_multicore_ecc_sshs(MASK_CPU0).unwrap();
        assert_eq!(&buf[..len], &[tc3xx::ssh::CPU0_PSPR, tc3xx::ssh::CPU0_DLMU]);

        let (all_buf, all_len) = collect_multicore_ecc_sshs(MASK_ALL_CORES).unwrap();
        assert_eq!(all_len, MAX_MULTICORE_ECC_SSHS);
        assert!(!all_buf[..all_len].contains(&tc3xx::ssh::CPU0_DSPR));
        assert!(all_buf[..all_len].contains(&tc3xx::ssh::CPU1_DSPR));
        assert!(all_buf[..all_len].contains(&tc3xx::ssh::CPU5_DLMU));

        let (sel_buf, sel_len) = collect_multicore_ecc_sshs(MASK_CPU1 | MASK_CPU3).unwrap();
        assert_eq!(
            &sel_buf[..sel_len],
            &[
                tc3xx::ssh::CPU1_DSPR,
                tc3xx::ssh::CPU1_PSPR,
                tc3xx::ssh::CPU1_DLMU,
                tc3xx::ssh::CPU3_DSPR,
                tc3xx::ssh::CPU3_PSPR,
                tc3xx::ssh::CPU3_DLMU,
            ]
        );

        let (_empty_buf, empty_len) = collect_multicore_ecc_sshs(0).unwrap();
        assert_eq!(empty_len, 0);
        assert_eq!(
            collect_multicore_ecc_sshs(0x40),
            Err(MtuError::InvalidSshIndex)
        );
    }
}
