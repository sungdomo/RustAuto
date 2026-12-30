//! Typed Safety Management Unit (SMU) driver for Infineon AURIX TC3xx and TC4xx.
//!
//! Provides alarm group status reading, configuration lock/unlock sequences
//! (`SMU_KEYS` guarded by TC3xx Safety `ENDINIT` or TC4xx `PROT`), alarm
//! reaction configuration (`AGxCF0..2`), and SMU command dispatch (`SMU_CMD`).

use core::ptr::{read_volatile, write_volatile};

use crate::dsync;

/// Error returned by SMU configuration or alarm status operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmuError {
    /// Alarm group index is out of range for the target AURIX family.
    InvalidAlarmGroup,
    /// Alarm bit index within a group must be in `0..=31`.
    InvalidAlarmIndex,
    /// SMU configuration registers are permanently locked or failed to unlock.
    Locked,
    /// Hardware denied the register-protection unlock (`ENDINIT` timeout or `PROT` state transition denied).
    ProtectionDenied,
}

/// Identifies a specific SMU alarm by `(group, index)` where `index` is `0..=31`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlarmId {
    /// Alarm group index (`0..=11` on TC3xx, `0..=15` on TC4xx).
    pub group: u8,
    /// Alarm bit index within the 32-bit group register (`0..=31`).
    pub index: u8,
}

impl AlarmId {
    /// Construct a new [`AlarmId`].
    #[inline(always)]
    pub const fn new(group: u8, index: u8) -> Self {
        Self { group, index }
    }

    /// Validate that `group < max_groups` and `index < 32`.
    #[inline(always)]
    pub const fn validate(self, max_groups: u8) -> Result<(), SmuError> {
        if self.group >= max_groups {
            return Err(SmuError::InvalidAlarmGroup);
        }
        if self.index >= 32 {
            return Err(SmuError::InvalidAlarmIndex);
        }
        Ok(())
    }

    /// Return the single-bit mask (`1 << index`) for this alarm.
    #[inline(always)]
    pub const fn bit_mask(self) -> u32 {
        1u32 << (self.index & 31)
    }
}

/// Internal SMU alarm reaction encoded across `AGxCF0` (bit 0), `AGxCF1`
/// (bit 1), and `AGxCF2` (bit 2).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmReaction {
    /// No internal reaction (`0b000`).
    None = 0b000,
    /// Interrupt Generation Configuration Set 0 (`0b010`).
    Igcs0 = 0b010,
    /// Interrupt Generation Configuration Set 1 (`0b011`).
    Igcs1 = 0b011,
    /// Interrupt Generation Configuration Set 2 (`0b100`).
    Igcs2 = 0b100,
    /// Non-Maskable Interrupt (`0b101`).
    Nmi = 0b101,
    /// System/Application Reset (`0b110`).
    Reset = 0b110,
    /// CPU Reset (`0b111`).
    CpuReset = 0b111,
}

impl AlarmReaction {
    /// Return `(cf0, cf1, cf2)` bit values corresponding to this reaction.
    #[inline(always)]
    pub const fn cf_bits(self) -> (bool, bool, bool) {
        let raw = self as u8;
        ((raw & 1) != 0, (raw & 2) != 0, (raw & 4) != 0)
    }

    /// Decode `(cf0, cf1, cf2)` bits into an [`AlarmReaction`].
    #[inline(always)]
    pub const fn from_cf_bits(cf0: bool, cf1: bool, cf2: bool) -> Self {
        let raw = (cf0 as u8) | ((cf1 as u8) << 1) | ((cf2 as u8) << 2);
        match raw {
            0b010 => Self::Igcs0,
            0b011 => Self::Igcs1,
            0b100 => Self::Igcs2,
            0b101 => Self::Nmi,
            0b110 => Self::Reset,
            0b111 => Self::CpuReset,
            _ => Self::None,
        }
    }
}

/// SMU command opcodes written to `SMU_CMD.CMD[3:0]`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmuCommand {
    /// Transition SMU from START to RUN state (`SMU_Start`, `0`).
    Start = 0,
    /// Activate the Fault Signaling Protocol (`SMU_ActivateFSP`, `1`).
    ActivateFsp = 1,
    /// Release the Fault Signaling Protocol (`SMU_ReleaseFSP`, `2`).
    ReleaseFsp = 2,
    /// Activate Port Emergency Stop (`SMU_ActivatePES`, `3`).
    ActivatePes = 3,
    /// Stop recovery timer (`SMU_StopRT`, `4`).
    StopRt = 4,
    /// Enable Alarm Status Clear (`SMU_ASCE`, `5`).
    Asce = 5,
    /// Software-trigger an alarm (`SMU_TriggerAlarm`, `6`).
    TriggerAlarm = 6,
    /// Trigger alive alarm test (`SMU_AliveAlarm`, `7`).
    AliveAlarm = 7,
}

/// Encode an `SMU_CMD` register word from `cmd` (`[3:0]`) and 4-bit `arg` (`[7:4]`).
#[inline(always)]
pub const fn encode_cmd(cmd: SmuCommand, arg: u8) -> u32 {
    (cmd as u32) | (((arg as u32) & 0xF) << 4)
}

/// Configuration key written to `SMU_KEYS.CFGLCK` to unlock SMU configuration registers (`0xBC`).
pub const KEYS_CFGLCK_UNLOCK: u32 = 0x0000_00BC;
/// Configuration key written to `SMU_KEYS.CFGLCK` to lock SMU configuration registers (`0x00`).
pub const KEYS_CFGLCK_LOCK: u32 = 0x0000_0000;
/// Bitmask for `SMU_KEYS.CFGLCK[7:0]`.
pub const KEYS_CFGLCK_MASK: u32 = 0x0000_00FF;

/// Update a single bit `mask` in `reg_val` according to `set`.
#[inline(always)]
pub const fn update_bit(reg_val: u32, mask: u32, set: bool) -> u32 {
    if set { reg_val | mask } else { reg_val & !mask }
}

struct SmuRegs {
    cmd: usize,
    keys: usize,
    ag0cf0: usize,
    agcf_stride: usize,
    ag0: usize,
    max_alarm_groups: u8,
}

impl SmuRegs {
    #[inline(always)]
    const fn ag_status_addr(&self, group: u8) -> Result<usize, SmuError> {
        if group >= self.max_alarm_groups {
            return Err(SmuError::InvalidAlarmGroup);
        }
        Ok(self.ag0 + (group as usize) * 4)
    }

    #[inline(always)]
    const fn ag_cf_addrs(&self, group: u8) -> Result<(usize, usize, usize), SmuError> {
        if group >= self.max_alarm_groups {
            return Err(SmuError::InvalidAlarmGroup);
        }
        let base = self.ag0cf0 + (group as usize) * self.agcf_stride;
        Ok((base, base + 4, base + 8))
    }

    #[inline]
    unsafe fn unlock_config(
        &self,
        with_unlocked: impl FnOnce(&mut dyn FnMut()) -> Result<(), SmuError>,
    ) -> Result<(), SmuError> {
        let keys = self.keys as *mut u32;
        let mut readback = 0u32;
        with_unlocked(&mut || unsafe {
            write_volatile(keys, KEYS_CFGLCK_UNLOCK);
            dsync();
            readback = read_volatile(keys);
        })?;
        if (readback & KEYS_CFGLCK_MASK) != KEYS_CFGLCK_UNLOCK {
            return Err(SmuError::Locked);
        }
        Ok(())
    }

    #[inline]
    unsafe fn lock_config(
        &self,
        with_unlocked: impl FnOnce(&mut dyn FnMut()) -> Result<(), SmuError>,
    ) -> Result<(), SmuError> {
        let keys = self.keys as *mut u32;
        with_unlocked(&mut || unsafe {
            write_volatile(keys, KEYS_CFGLCK_LOCK);
            dsync();
        })
    }

    #[inline]
    unsafe fn send_command(&self, cmd: SmuCommand, arg: u8) {
        unsafe {
            write_volatile(self.cmd as *mut u32, encode_cmd(cmd, arg));
            dsync();
        }
    }

    #[inline]
    unsafe fn start(&self) {
        unsafe { self.send_command(SmuCommand::Start, 0) }
    }

    #[inline]
    unsafe fn read_alarm_group(&self, group: u8) -> Result<u32, SmuError> {
        let addr = self.ag_status_addr(group)?;
        Ok(unsafe { read_volatile(addr as *const u32) })
    }

    #[inline]
    unsafe fn clear_alarm(
        &self,
        alarm: AlarmId,
        with_unlocked: impl FnOnce(&mut dyn FnMut()) -> Result<(), SmuError>,
    ) -> Result<(), SmuError> {
        alarm.validate(self.max_alarm_groups)?;
        let addr = self.ag_status_addr(alarm.group)? as *mut u32;
        unsafe {
            self.send_command(SmuCommand::Asce, 0);
        }
        with_unlocked(&mut || unsafe {
            write_volatile(addr, alarm.bit_mask());
            dsync();
        })?;
        Ok(())
    }

    #[inline]
    unsafe fn configure_alarm_reaction(
        &self,
        alarm: AlarmId,
        reaction: AlarmReaction,
        with_unlocked: impl FnOnce(&mut dyn FnMut()) -> Result<(), SmuError>,
    ) -> Result<(), SmuError> {
        alarm.validate(self.max_alarm_groups)?;
        let (cf0_addr, cf1_addr, cf2_addr) = self.ag_cf_addrs(alarm.group)?;
        let mask = alarm.bit_mask();
        let (b0, b1, b2) = reaction.cf_bits();
        with_unlocked(&mut || unsafe {
            let p0 = cf0_addr as *mut u32;
            let p1 = cf1_addr as *mut u32;
            let p2 = cf2_addr as *mut u32;
            write_volatile(p0, update_bit(read_volatile(p0), mask, b0));
            write_volatile(p1, update_bit(read_volatile(p1), mask, b1));
            write_volatile(p2, update_bit(read_volatile(p2), mask, b2));
            dsync();
        })?;
        Ok(())
    }
}

/// AURIX TC3xx (`TC1.6.2`) Safety Management Unit (`SMU`) helpers.
pub mod tc3xx {
    use core::marker::PhantomData;

    use super::{AlarmId, AlarmReaction, SmuCommand, SmuError, SmuRegs};
    use crate::endinit::tc3xx as endinit;

    /// Base address of the AURIX TC3xx `SMU` module (`0xF003_6800`).
    pub const SMU_BASE: usize = 0xF003_6800;
    /// `SMU_CLC` Clock Control Register (`0xF003_6800`).
    pub const SMU_CLC: usize = SMU_BASE;
    /// `SMU_CMD` Command Register (`0xF003_6820`).
    pub const SMU_CMD: usize = SMU_BASE + 0x0020;
    /// `SMU_STS` Status Register (`0xF003_6824`).
    pub const SMU_STS: usize = SMU_BASE + 0x0024;
    /// `SMU_FSP` Fault Signaling Protocol Register (`0xF003_6828`).
    pub const SMU_FSP: usize = SMU_BASE + 0x0028;
    /// `SMU_AGC` Alarm Global Configuration Register (`0xF003_682C`).
    pub const SMU_AGC: usize = SMU_BASE + 0x002C;
    /// `SMU_KEYS` Key Register (`0xF003_6838`).
    pub const SMU_KEYS: usize = SMU_BASE + 0x0038;
    /// Base address of `SMU_AG0CF0` (`0xF003_6900`, stride `0x0C` per group).
    pub const SMU_AG0CF0: usize = SMU_BASE + 0x0100;
    /// Byte stride between consecutive `SMU_AGxCF0..2` blocks (`0x0C`).
    pub const SMU_AGCF_STRIDE: usize = 0x0C;
    /// Base address of `SMU_AG0` Alarm Status registers (`0xF003_69C0`, stride `0x04`).
    pub const SMU_AG0: usize = SMU_BASE + 0x01C0;
    /// Number of TC3xx SMU alarm groups (`AG0..AG11`).
    pub const MAX_ALARM_GROUPS: u8 = 12;

    const REGS: SmuRegs = SmuRegs {
        cmd: SMU_CMD,
        keys: SMU_KEYS,
        ag0cf0: SMU_AG0CF0,
        agcf_stride: SMU_AGCF_STRIDE,
        ag0: SMU_AG0,
        max_alarm_groups: MAX_ALARM_GROUPS,
    };

    /// Return the MMIO address of `SMU_AG<group>` alarm status register.
    #[inline(always)]
    pub const fn ag_status_addr(group: u8) -> Result<usize, SmuError> {
        REGS.ag_status_addr(group)
    }

    /// Return the MMIO addresses `(CF0, CF1, CF2)` for alarm `group`.
    #[inline(always)]
    pub const fn ag_cf_addrs(group: u8) -> Result<(usize, usize, usize), SmuError> {
        REGS.ag_cf_addrs(group)
    }

    /// Unlock TC3xx SMU configuration registers by writing `0xBC` to `SMU_KEYS`
    /// under Safety `ENDINIT`.
    ///
    /// Returns `Err(SmuError::Locked)` if `SMU_KEYS.CFGLCK` does not read back
    /// `0xBC` (for example, if permanent lock `PERLCK` is active).
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. The caller must re-lock
    /// via [`lock_config`] after completing configuration writes.
    #[inline]
    pub unsafe fn unlock_config() -> Result<(), SmuError> {
        unsafe {
            REGS.unlock_config(|f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Lock TC3xx SMU configuration registers by clearing `SMU_KEYS.CFGLCK`
    /// under Safety `ENDINIT`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn lock_config() -> Result<(), SmuError> {
        unsafe {
            REGS.lock_config(|f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Scoped RAII guard that unlocks TC3xx SMU configuration registers on entry
    /// and re-locks them on drop.
    #[must_use = "dropping the guard immediately re-locks SMU configuration registers"]
    pub struct SmuConfigGuard {
        _not_send: PhantomData<*mut ()>,
    }

    impl SmuConfigGuard {
        /// Unlock TC3xx SMU configuration registers and return a guard that
        /// re-locks them when dropped.
        ///
        /// # Safety
        /// Requires TC3xx silicon and supervisor privilege.
        #[inline]
        pub unsafe fn unlock() -> Result<Self, SmuError> {
            unsafe { unlock_config()? };
            Ok(Self {
                _not_send: PhantomData,
            })
        }
    }

    impl Drop for SmuConfigGuard {
        #[inline]
        fn drop(&mut self) {
            // SAFETY: The guard was constructed via `SmuConfigGuard::unlock`.
            let _ = unsafe { lock_config() };
        }
    }

    /// Send a command to `SMU_CMD`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn send_command(cmd: SmuCommand, arg: u8) {
        unsafe { REGS.send_command(cmd, arg) }
    }

    /// Transition the TC3xx SMU from START state to RUN state (`SMU_Start`).
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege. Alarm reactions should
    /// be configured before starting the SMU.
    #[inline]
    pub unsafe fn start() {
        unsafe { REGS.start() }
    }

    /// Read the 32-bit alarm status bitmask for `group` (`0..=11`).
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn read_alarm_group(group: u8) -> Result<u32, SmuError> {
        unsafe { REGS.read_alarm_group(group) }
    }

    /// Clear a latched alarm flag by issuing `SMU_ASCE` and writing `1 << index`
    /// to `SMU_AG<group>` under Safety `ENDINIT`.
    ///
    /// # Safety
    /// Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn clear_alarm(alarm: AlarmId) -> Result<(), SmuError> {
        unsafe {
            REGS.clear_alarm(alarm, |f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Configure the internal reaction for `alarm` across `SMU_AG<g>CF0..2`
    /// under Safety `ENDINIT`.
    ///
    /// Callers should hold [`SmuConfigGuard`] (or call [`unlock_config`]) before
    /// invoking this function.
    ///
    /// # Safety
    /// Requires TC3xx silicon, supervisor privilege, and unlocked SMU
    /// configuration registers.
    #[inline]
    pub unsafe fn configure_alarm_reaction(
        alarm: AlarmId,
        reaction: AlarmReaction,
    ) -> Result<(), SmuError> {
        unsafe {
            REGS.configure_alarm_reaction(alarm, reaction, |f| {
                endinit::try_with_safety_endinit_unlocked(f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }
}

/// AURIX TC4xx (`TC1.8`) Safety Management Unit (`SMU_SAFE0`) helpers using `PROT`.
pub mod tc4xx {
    use core::marker::PhantomData;

    use super::{AlarmId, AlarmReaction, SmuCommand, SmuError, SmuRegs};
    use crate::endinit::tc4xx as prot;

    /// Base address of the AURIX TC4xx `SMU_SAFE0` module (`0xF002_8000`).
    pub const SMU_BASE: usize = 0xF002_8000;
    /// `SMU_SAFE0` `PROTSE` register (`0xF002_8010`).
    pub const SMU_PROTSE: usize = SMU_BASE + 0x0010;
    /// `SMU_CMD` Command Register (`0xF002_8020`).
    pub const SMU_CMD: usize = SMU_BASE + 0x0020;
    /// `SMU_STS` Status Register (`0xF002_8024`).
    pub const SMU_STS: usize = SMU_BASE + 0x0024;
    /// `SMU_AGC` Alarm Global Configuration Register (`0xF002_802C`).
    pub const SMU_AGC: usize = SMU_BASE + 0x002C;
    /// `SMU_KEYS` Key Register (`0xF002_8038`).
    pub const SMU_KEYS: usize = SMU_BASE + 0x0038;
    /// Base address of `SMU_AG0CF0` (`0xF002_8100`, stride `0x0C` per group).
    pub const SMU_AG0CF0: usize = SMU_BASE + 0x0100;
    /// Byte stride between consecutive `SMU_AGxCF0..2` blocks (`0x0C`).
    pub const SMU_AGCF_STRIDE: usize = 0x0C;
    /// Base address of `SMU_AG0` Alarm Status registers (`0xF002_8200`, stride `0x04`).
    pub const SMU_AG0: usize = SMU_BASE + 0x0200;
    /// Number of TC4xx `SMU_SAFE0` alarm groups (`AG0..AG15`).
    pub const MAX_ALARM_GROUPS: u8 = 16;

    const REGS: SmuRegs = SmuRegs {
        cmd: SMU_CMD,
        keys: SMU_KEYS,
        ag0cf0: SMU_AG0CF0,
        agcf_stride: SMU_AGCF_STRIDE,
        ag0: SMU_AG0,
        max_alarm_groups: MAX_ALARM_GROUPS,
    };

    /// Return the MMIO address of `SMU_AG<group>` alarm status register.
    #[inline(always)]
    pub const fn ag_status_addr(group: u8) -> Result<usize, SmuError> {
        REGS.ag_status_addr(group)
    }

    /// Return the MMIO addresses `(CF0, CF1, CF2)` for alarm `group`.
    #[inline(always)]
    pub const fn ag_cf_addrs(group: u8) -> Result<(usize, usize, usize), SmuError> {
        REGS.ag_cf_addrs(group)
    }

    /// Unlock TC4xx SMU configuration registers by writing `0xBC` to `SMU_KEYS`
    /// under `SMU_PROTSE`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `SMU_PROTSE`.
    #[inline]
    pub unsafe fn unlock_config() -> Result<(), SmuError> {
        unsafe {
            REGS.unlock_config(|f| {
                prot::try_with_prot_config(SMU_PROTSE, f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Lock TC4xx SMU configuration registers by clearing `SMU_KEYS.CFGLCK`
    /// under `SMU_PROTSE`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `SMU_PROTSE`.
    #[inline]
    pub unsafe fn lock_config() -> Result<(), SmuError> {
        unsafe {
            REGS.lock_config(|f| {
                prot::try_with_prot_config(SMU_PROTSE, f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Scoped RAII guard that unlocks TC4xx SMU configuration registers on entry
    /// and re-locks them on drop.
    #[must_use = "dropping the guard immediately re-locks SMU configuration registers"]
    pub struct SmuConfigGuard {
        _not_send: PhantomData<*mut ()>,
    }

    impl SmuConfigGuard {
        /// Unlock TC4xx SMU configuration registers and return a guard that
        /// re-locks them when dropped.
        ///
        /// # Safety
        /// Requires TC4xx silicon and bus-master permission on `SMU_PROTSE`.
        #[inline]
        pub unsafe fn unlock() -> Result<Self, SmuError> {
            unsafe { unlock_config()? };
            Ok(Self {
                _not_send: PhantomData,
            })
        }
    }

    impl Drop for SmuConfigGuard {
        #[inline]
        fn drop(&mut self) {
            // SAFETY: The guard was constructed via `SmuConfigGuard::unlock`.
            let _ = unsafe { lock_config() };
        }
    }

    /// Send a command to `SMU_CMD`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn send_command(cmd: SmuCommand, arg: u8) {
        unsafe { REGS.send_command(cmd, arg) }
    }

    /// Transition the TC4xx SMU from START state to RUN state (`SMU_Start`).
    ///
    /// # Safety
    /// Requires TC4xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn start() {
        unsafe { REGS.start() }
    }

    /// Read the 32-bit alarm status bitmask for `group` (`0..=15`).
    ///
    /// # Safety
    /// Requires TC4xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn read_alarm_group(group: u8) -> Result<u32, SmuError> {
        unsafe { REGS.read_alarm_group(group) }
    }

    /// Clear a latched alarm flag by issuing `SMU_ASCE` and writing `1 << index`
    /// to `SMU_AG<group>` under `SMU_PROTSE`.
    ///
    /// # Safety
    /// Requires TC4xx silicon and bus-master permission on `SMU_PROTSE`.
    #[inline]
    pub unsafe fn clear_alarm(alarm: AlarmId) -> Result<(), SmuError> {
        unsafe {
            REGS.clear_alarm(alarm, |f| {
                prot::try_with_prot_config(SMU_PROTSE, f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }

    /// Configure the internal reaction for `alarm` across `SMU_AG<g>CF0..2`
    /// under `SMU_PROTSE`.
    ///
    /// Callers should hold [`SmuConfigGuard`] (or call [`unlock_config`]) before
    /// invoking this function.
    ///
    /// # Safety
    /// Requires TC4xx silicon, bus-master permission on `SMU_PROTSE`, and
    /// unlocked SMU configuration registers.
    #[inline]
    pub unsafe fn configure_alarm_reaction(
        alarm: AlarmId,
        reaction: AlarmReaction,
    ) -> Result<(), SmuError> {
        unsafe {
            REGS.configure_alarm_reaction(alarm, reaction, |f| {
                prot::try_with_prot_config(SMU_PROTSE, f).map_err(|_| SmuError::ProtectionDenied)
            })
        }
    }
}
