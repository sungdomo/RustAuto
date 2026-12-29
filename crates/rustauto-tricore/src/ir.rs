//! Interrupt Router (`IR`) and Service Request Control (`SRC`) driver for
//! Infineon AURIX TC3xx (`TC1.6.2`) and TC4xx (`TC1.8`).
//!
//! Provides volatile MMIO accessors with explicit `dsync`/`isync` memory
//! barriers for configuring priority (`SRPN`), service request enable (`SRE`),
//! type of service (`TOS`), and software request set/clear (`SETR`/`CLRR`),
//! alongside compile-time vector registration macros ([`crate::tricore_interrupt!`]
//! and [`crate::tricore_inttab!`]).

use crate::{csfr, mfcr};

/// `SRPN[7:0]` (bits `[7:0]`): Service Request Priority Number (`0` = disabled, `1..=255`).
pub const SRPN_MASK: u32 = 0x0000_00FF;
/// `SRE` (bit `10`): Service Request Enable (`1` = enabled, `0` = disabled).
pub const SRE_MASK: u32 = 1 << 10;
/// `SRR` (bit `24`): Service Request Flag (read-only status; `1` = pending).
pub const SRR_MASK: u32 = 1 << 24;
/// `CLRR` (bit `25`): Clear Service Request Bit (write `1` to clear `SRR`).
pub const CLRR_MASK: u32 = 1 << 25;
/// `SETR` (bit `26`): Set Service Request Bit (write `1` to trigger software request).
pub const SETR_MASK: u32 = 1 << 26;
/// `IOV` (bit `27`): Interrupt Trigger Overflow Status Bit (read-only).
pub const IOV_MASK: u32 = 1 << 27;
/// `IOVCLR` (bit `28`): Interrupt Trigger Overflow Clear Bit (write `1` to clear `IOV`).
pub const IOVCLR_MASK: u32 = 1 << 28;
/// `SWS` (bit `29`): Software Sticky Status Bit (read-only).
pub const SWS_MASK: u32 = 1 << 29;
/// `SWSCLR` (bit `30`): Software Sticky Clear Bit (write `1` to clear `SWS`).
pub const SWSCLR_MASK: u32 = 1 << 30;

/// Mask of write-1-to-trigger action bits that must be cleared before a
/// read-modify-write on any `SRC` register.
pub const SRC_WRITE_ACTION_MASK: u32 = CLRR_MASK | SETR_MASK | IOVCLR_MASK | SWSCLR_MASK;

/// `ICR.CCPN[7:0]` (bits `[7:0]`): Current CPU Priority Number.
pub const ICR_CCPN_MASK: u32 = 0x0000_00FF;
/// `ICR.IE` (bit `15`): Global Interrupt Enable status (`1` = enabled).
pub const ICR_IE_MASK: u32 = 1 << 15;
/// `ICR.PIPN[23:16]` (bits `[23:16]`): Pending Interrupt Priority Number.
pub const ICR_PIPN_MASK: u32 = 0x00FF_0000;

/// Handle to a 32-bit TriCore Service Request Control (`SRC`) MMIO register.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SrcReg {
    addr: usize,
}

impl SrcReg {
    /// Construct a new [`SrcReg`] handle for the 4-byte-aligned MMIO address `addr`.
    ///
    /// # Panics
    /// Panics if `addr` is not 4-byte aligned.
    #[inline(always)]
    pub const fn new(addr: usize) -> Self {
        assert!(
            addr.is_multiple_of(4),
            "SRC register address must be 4-byte aligned"
        );
        Self { addr }
    }

    /// Return the raw MMIO byte address of this `SRC` register.
    #[inline(always)]
    pub const fn addr(self) -> usize {
        self.addr
    }

    /// Return a mutable pointer to this 32-bit `SRC` register.
    #[inline(always)]
    pub const fn as_mut_ptr(self) -> *mut u32 {
        self.addr as *mut u32
    }

    /// Return a const pointer to this 32-bit `SRC` register.
    #[inline(always)]
    pub const fn as_ptr(self) -> *const u32 {
        self.addr as *const u32
    }
}

/// Read the current core's Interrupt Control Register (`ICR`, CSFR `0xFE2C`).
///
/// # Safety
/// Executes `mfcr d[c], 0xFE2C`, which requires supervisor or permitted privilege.
#[inline(always)]
pub unsafe fn read_icr() -> u32 {
    unsafe { mfcr::<{ csfr::ICR }>() }
}

/// Return the current CPU priority number (`ICR.CCPN`, `0..=255`).
///
/// # Safety
/// Reads `ICR` via [`read_icr`].
#[inline(always)]
pub unsafe fn current_cpu_priority() -> u8 {
    (unsafe { read_icr() } & ICR_CCPN_MASK) as u8
}

/// Return `true` if global interrupts are currently enabled (`ICR.IE == 1`).
///
/// # Safety
/// Reads `ICR` via [`read_icr`].
#[inline(always)]
pub unsafe fn interrupts_enabled() -> bool {
    (unsafe { read_icr() } & ICR_IE_MASK) != 0
}

/// AURIX TC3xx (`TC1.6.2`) Interrupt Router (`IR` / `SRC`) APIs.
///
/// Register addresses and bitfields match the Infineon AURIX TC3xx User's
/// Manual Part 1, Chapter 16 (Interrupt Router).
pub mod tc3xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{
        CLRR_MASK, IOVCLR_MASK, SETR_MASK, SRC_WRITE_ACTION_MASK, SRE_MASK, SRPN_MASK, SRR_MASK,
        SWSCLR_MASK, SrcReg,
    };
    use crate::smp::CoreId;
    use crate::{dsync, isync};

    /// Base address of the AURIX TC3xx `SRC` register bank (`0xF003_8000`).
    pub const SRC_BASE: usize = 0xF003_8000;
    /// Base address of `SRC_GPSR00` (General Purpose Service Request group 0, node 0).
    pub const GPSR0_SR0: usize = 0xF003_8990;
    /// Byte stride between TC3xx GPSR groups (`0x20`).
    pub const GPSR_GROUP_STRIDE: usize = 0x20;
    /// Byte stride between nodes within a TC3xx GPSR group (`0x04`).
    pub const GPSR_NODE_STRIDE: usize = 0x04;
    /// Bit shift of `SRC.TOS` on TC3xx (bits `[13:11]`).
    pub const TOS_SHIFT: u32 = 11;
    /// Bit mask of `SRC.TOS` on TC3xx (`0x7 << 11`).
    pub const TOS_MASK: u32 = 0x7 << TOS_SHIFT;

    /// AURIX TC3xx Type of Service (`SRC.TOS`) routing target.
    ///
    /// Note that on TC3xx, `TOS = 1` selects the DMA engine and `TOS = 2..=6`
    /// select `CPU1..=CPU5`.
    #[repr(u8)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Tos {
        /// Route service request to `CPU0` (`TOS = 0`).
        Cpu0 = 0,
        /// Route service request to the DMA engine (`TOS = 1`).
        Dma = 1,
        /// Route service request to `CPU1` (`TOS = 2`).
        Cpu1 = 2,
        /// Route service request to `CPU2` (`TOS = 3`).
        Cpu2 = 3,
        /// Route service request to `CPU3` (`TOS = 4`).
        Cpu3 = 4,
        /// Route service request to `CPU4` (`TOS = 5`).
        Cpu4 = 5,
        /// Route service request to `CPU5` (`TOS = 6`).
        Cpu5 = 6,
    }

    impl Tos {
        /// Map a [`CoreId`] (`CPU0..CPU5`) to its TC3xx `SRC.TOS` encoding.
        #[inline(always)]
        pub const fn from_core(core: CoreId) -> Self {
            match core {
                CoreId::Cpu0 => Self::Cpu0,
                CoreId::Cpu1 => Self::Cpu1,
                CoreId::Cpu2 => Self::Cpu2,
                CoreId::Cpu3 => Self::Cpu3,
                CoreId::Cpu4 => Self::Cpu4,
                CoreId::Cpu5 => Self::Cpu5,
            }
        }

        /// Decode a raw 3-bit `SRC.TOS` field (`0..=6`) into a [`Tos`].
        #[inline(always)]
        pub const fn from_bits(bits: u8) -> Option<Self> {
            match bits {
                0 => Some(Self::Cpu0),
                1 => Some(Self::Dma),
                2 => Some(Self::Cpu1),
                3 => Some(Self::Cpu2),
                4 => Some(Self::Cpu3),
                5 => Some(Self::Cpu4),
                6 => Some(Self::Cpu5),
                _ => None,
            }
        }
    }

    /// Return the MMIO address of `SRC_GPSR<group><node>` (`group` in `0..=5`, `node` in `0..=7`).
    ///
    /// # Panics
    /// Panics if `group > 5` or `node > 7`.
    #[inline(always)]
    pub const fn gpsr_addr(group: u8, node: u8) -> usize {
        assert!(group <= 5, "TC3xx GPSR group must be in 0..=5");
        assert!(node <= 7, "TC3xx GPSR node must be in 0..=7");
        GPSR0_SR0 + (group as usize) * GPSR_GROUP_STRIDE + (node as usize) * GPSR_NODE_STRIDE
    }

    /// Return a [`SrcReg`] handle for `SRC_GPSR<group><node>`.
    ///
    /// # Panics
    /// Panics if `group > 5` or `node > 7`.
    #[inline(always)]
    pub const fn gpsr_src(group: u8, node: u8) -> SrcReg {
        SrcReg::new(gpsr_addr(group, node))
    }

    /// Encode a TC3xx `SRC` register value from `priority` (`SRPN`), `tos` (`TOS`), and `enable` (`SRE`).
    #[inline(always)]
    pub const fn encode_src(priority: u8, tos: Tos, enable: bool) -> u32 {
        let mut val = (priority as u32) | ((tos as u32) << TOS_SHIFT);
        if enable {
            val |= SRE_MASK;
        }
        val
    }

    /// Decode `SRPN` (`0..=255`) from a raw TC3xx `SRC` register value.
    #[inline(always)]
    pub const fn decode_priority(raw: u32) -> u8 {
        (raw & SRPN_MASK) as u8
    }

    /// Decode `TOS` from a raw TC3xx `SRC` register value.
    #[inline(always)]
    pub const fn decode_tos(raw: u32) -> Option<Tos> {
        Tos::from_bits(((raw & TOS_MASK) >> TOS_SHIFT) as u8)
    }

    /// Return `true` if `SRE` is set in a raw `SRC` register value.
    #[inline(always)]
    pub const fn is_enabled_raw(raw: u32) -> bool {
        (raw & SRE_MASK) != 0
    }

    /// Return `true` if `SRR` (pending flag) is set in a raw `SRC` register value.
    #[inline(always)]
    pub const fn is_pending_raw(raw: u32) -> bool {
        (raw & SRR_MASK) != 0
    }

    /// Initialize a TC3xx `SRC` node with `tos` and `priority`, leaving `SRE = 0`
    /// and clearing any stale pending/overflow/sticky flags (`IfxSrc_init` semantics).
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` MMIO register and requires
    /// supervisor privilege to configure the Interrupt Router.
    #[inline]
    pub unsafe fn init(src: SrcReg, tos: Tos, priority: u8) {
        let val = encode_src(priority, tos, false) | CLRR_MASK | IOVCLR_MASK | SWSCLR_MASK;
        unsafe {
            write_volatile(src.as_mut_ptr(), val);
        }
        dsync();
        isync();
    }

    /// Initialize a TC3xx `SRC` node to target `core` at `priority` (with `SRE = 0`).
    ///
    /// # Safety
    /// Same requirements as [`init`].
    #[inline]
    pub unsafe fn init_for_core(src: SrcReg, core: CoreId, priority: u8) {
        unsafe { init(src, Tos::from_core(core), priority) };
    }

    /// Enable service request generation (`SRE = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a configured TC3xx `SRC` register whose target vector
    /// slot is populated in the target core's `BIV` table.
    #[inline]
    pub unsafe fn enable(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | SRE_MASK);
        }
        dsync();
        isync();
    }

    /// Disable service request generation (`SRE = 0`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register.
    #[inline]
    pub unsafe fn disable(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur & !SRE_MASK);
        }
        dsync();
        isync();
    }

    /// Trigger a software service request (`SETR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register; if `SRE = 1` and global
    /// interrupts are enabled on the target core, the registered ISR may execute
    /// immediately.
    #[inline]
    pub unsafe fn set_request(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | SETR_MASK);
        }
        dsync();
        isync();
    }

    /// Clear a pending service request (`CLRR = 1`, `SWSCLR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register.
    #[inline]
    pub unsafe fn clear_request(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | CLRR_MASK | SWSCLR_MASK);
        }
        dsync();
        isync();
    }

    /// Clear the interrupt trigger overflow flag (`IOVCLR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register.
    #[inline]
    pub unsafe fn clear_overflow(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | IOVCLR_MASK);
        }
        dsync();
        isync();
    }

    /// Return `true` if `src` currently has a pending service request (`SRR == 1`).
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register.
    #[inline]
    pub unsafe fn is_pending(src: SrcReg) -> bool {
        is_pending_raw(unsafe { read_volatile(src.as_ptr()) })
    }

    /// Return `true` if `src` is currently enabled (`SRE == 1`).
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC` register.
    #[inline]
    pub unsafe fn is_enabled(src: SrcReg) -> bool {
        is_enabled_raw(unsafe { read_volatile(src.as_ptr()) })
    }
}

/// AURIX TC4xx (`TC1.8`) Interrupt Router (`INT` / `SRC`) APIs.
///
/// Register addresses and bitfields match the Infineon AURIX TC4Dx User's
/// Manual (4-bit `TOS` in bits `[15:12]` and 3-bit `VM` in bits `[18:16]`).
pub mod tc4xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{
        CLRR_MASK, IOVCLR_MASK, SETR_MASK, SRC_WRITE_ACTION_MASK, SRE_MASK, SRPN_MASK, SRR_MASK,
        SWSCLR_MASK, SrcReg,
    };
    use crate::smp::CoreId;
    use crate::{dsync, isync};

    /// Base address of the AURIX TC4xx Interrupt Router (`INT`, `0xF443_0000`).
    pub const INT_BASE: usize = 0xF443_0000;
    /// Base address of the AURIX TC4xx `SRC` register bank (`0xF443_2000`).
    pub const SRC_BASE: usize = 0xF443_2000;
    /// Bit shift of `SRC.TOS` on TC4xx (bits `[15:12]`).
    pub const TOS_SHIFT: u32 = 12;
    /// Bit mask of `SRC.TOS` on TC4xx (`0xF << 12`).
    pub const TOS_MASK: u32 = 0xF << TOS_SHIFT;
    /// Bit shift of `SRC.VM` on TC4xx (bits `[18:16]`).
    pub const VM_SHIFT: u32 = 16;
    /// Bit mask of `SRC.VM` on TC4xx (`0x7 << 16`).
    pub const VM_MASK: u32 = 0x7 << VM_SHIFT;
    /// Maximum virtual machine index (`VM0..=VM7`).
    pub const MAX_VM_ID: u8 = 7;

    /// AURIX TC4xx Type of Service (`SRC.TOS`) routing target.
    #[repr(u8)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Tos {
        /// Route service request to `CPU0` (`TOS = 0`).
        Cpu0 = 0,
        /// Route service request to `CPU1` (`TOS = 1`).
        Cpu1 = 1,
        /// Route service request to `CPU2` (`TOS = 2`).
        Cpu2 = 2,
        /// Route service request to `CPU3` (`TOS = 3`).
        Cpu3 = 3,
        /// Route service request to `CPU4` (`TOS = 4`).
        Cpu4 = 4,
        /// Route service request to `CPU5` (`TOS = 5`).
        Cpu5 = 5,
        /// Route service request to `DMA0` (`TOS = 6`).
        Dma0 = 6,
        /// Route service request to `DMA1` (`TOS = 7`).
        Dma1 = 7,
        /// Route service request to `CPUcs` (`TOS = 8`).
        CpuCs = 8,
    }

    impl Tos {
        /// Map a [`CoreId`] (`CPU0..CPU5`) to its TC4xx `SRC.TOS` encoding.
        #[inline(always)]
        pub const fn from_core(core: CoreId) -> Self {
            match core {
                CoreId::Cpu0 => Self::Cpu0,
                CoreId::Cpu1 => Self::Cpu1,
                CoreId::Cpu2 => Self::Cpu2,
                CoreId::Cpu3 => Self::Cpu3,
                CoreId::Cpu4 => Self::Cpu4,
                CoreId::Cpu5 => Self::Cpu5,
            }
        }

        /// Decode a raw 4-bit `SRC.TOS` field (`0..=8`) into a [`Tos`].
        #[inline(always)]
        pub const fn from_bits(bits: u8) -> Option<Self> {
            match bits {
                0 => Some(Self::Cpu0),
                1 => Some(Self::Cpu1),
                2 => Some(Self::Cpu2),
                3 => Some(Self::Cpu3),
                4 => Some(Self::Cpu4),
                5 => Some(Self::Cpu5),
                6 => Some(Self::Dma0),
                7 => Some(Self::Dma1),
                8 => Some(Self::CpuCs),
                _ => None,
            }
        }
    }

    /// Encode a TC4xx `SRC` register value for `VM0` from `priority`, `tos`, and `enable`.
    #[inline(always)]
    pub const fn encode_src(priority: u8, tos: Tos, enable: bool) -> u32 {
        encode_src_vm(priority, tos, 0, enable)
    }

    /// Encode a TC4xx `SRC` register value with explicit `vm` (`0..=7`), `priority`, `tos`, and `enable`.
    ///
    /// # Panics
    /// Panics if `vm > 7`.
    #[inline(always)]
    pub const fn encode_src_vm(priority: u8, tos: Tos, vm: u8, enable: bool) -> u32 {
        assert!(vm <= MAX_VM_ID, "TC4xx SRC VM index must be in 0..=7");
        let mut val = (priority as u32) | ((tos as u32) << TOS_SHIFT) | ((vm as u32) << VM_SHIFT);
        if enable {
            val |= SRE_MASK;
        }
        val
    }

    /// Decode `SRPN` (`0..=255`) from a raw TC4xx `SRC` register value.
    #[inline(always)]
    pub const fn decode_priority(raw: u32) -> u8 {
        (raw & SRPN_MASK) as u8
    }

    /// Decode `TOS` from a raw TC4xx `SRC` register value.
    #[inline(always)]
    pub const fn decode_tos(raw: u32) -> Option<Tos> {
        Tos::from_bits(((raw & TOS_MASK) >> TOS_SHIFT) as u8)
    }

    /// Decode `VM` (`0..=7`) from a raw TC4xx `SRC` register value.
    #[inline(always)]
    pub const fn decode_vm(raw: u32) -> u8 {
        ((raw & VM_MASK) >> VM_SHIFT) as u8
    }

    /// Return `true` if `SRE` is set in a raw `SRC` register value.
    #[inline(always)]
    pub const fn is_enabled_raw(raw: u32) -> bool {
        (raw & SRE_MASK) != 0
    }

    /// Return `true` if `SRR` (pending flag) is set in a raw `SRC` register value.
    #[inline(always)]
    pub const fn is_pending_raw(raw: u32) -> bool {
        (raw & SRR_MASK) != 0
    }

    /// Initialize a TC4xx `SRC` node with `tos` and `priority` (targeting `VM0`),
    /// leaving `SRE = 0` and clearing any stale pending/overflow/sticky flags.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` MMIO register and requires
    /// sufficient privilege/APU permissions to configure the Interrupt Router.
    #[inline]
    pub unsafe fn init(src: SrcReg, tos: Tos, priority: u8) {
        unsafe { init_for_vm(src, tos, 0, priority) };
    }

    /// Initialize a TC4xx `SRC` node to target `core` (`VM0`) at `priority` (with `SRE = 0`).
    ///
    /// # Safety
    /// Same requirements as [`init`].
    #[inline]
    pub unsafe fn init_for_core(src: SrcReg, core: CoreId, priority: u8) {
        unsafe { init_for_vm(src, Tos::from_core(core), 0, priority) };
    }

    /// Initialize a TC4xx `SRC` node with `tos`, `vm` (`0..=7`), and `priority` (with `SRE = 0`).
    ///
    /// # Safety
    /// Same requirements as [`init`].
    #[inline]
    pub unsafe fn init_for_vm(src: SrcReg, tos: Tos, vm: u8, priority: u8) {
        let val = encode_src_vm(priority, tos, vm, false) | CLRR_MASK | IOVCLR_MASK | SWSCLR_MASK;
        unsafe {
            write_volatile(src.as_mut_ptr(), val);
        }
        dsync();
        isync();
    }

    /// Enable service request generation (`SRE = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a configured TC4xx `SRC` register whose target vector
    /// slot is populated in the target core's `BIV` table.
    #[inline]
    pub unsafe fn enable(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | SRE_MASK);
        }
        dsync();
        isync();
    }

    /// Disable service request generation (`SRE = 0`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register.
    #[inline]
    pub unsafe fn disable(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur & !SRE_MASK);
        }
        dsync();
        isync();
    }

    /// Trigger a software service request (`SETR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register; if `SRE = 1` and global
    /// interrupts are enabled on the target core, the registered ISR may execute
    /// immediately.
    #[inline]
    pub unsafe fn set_request(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | SETR_MASK);
        }
        dsync();
        isync();
    }

    /// Clear a pending service request (`CLRR = 1`, `SWSCLR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register.
    #[inline]
    pub unsafe fn clear_request(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | CLRR_MASK | SWSCLR_MASK);
        }
        dsync();
        isync();
    }

    /// Clear the interrupt trigger overflow flag (`IOVCLR = 1`) on `src`.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register.
    #[inline]
    pub unsafe fn clear_overflow(src: SrcReg) {
        let ptr = src.as_mut_ptr();
        unsafe {
            let cur = read_volatile(ptr) & !SRC_WRITE_ACTION_MASK;
            write_volatile(ptr, cur | IOVCLR_MASK);
        }
        dsync();
        isync();
    }

    /// Return `true` if `src` currently has a pending service request (`SRR == 1`).
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register.
    #[inline]
    pub unsafe fn is_pending(src: SrcReg) -> bool {
        is_pending_raw(unsafe { read_volatile(src.as_ptr()) })
    }

    /// Return `true` if `src` is currently enabled (`SRE == 1`).
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC` register.
    #[inline]
    pub unsafe fn is_enabled(src: SrcReg) -> bool {
        is_enabled_raw(unsafe { read_volatile(src.as_ptr()) })
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tricore_core_index {
    (Cpu0) => {
        "0"
    };
    (Cpu1) => {
        "1"
    };
    (Cpu2) => {
        "2"
    };
    (Cpu3) => {
        "3"
    };
    (Cpu4) => {
        "4"
    };
    (Cpu5) => {
        "5"
    };
}

/// Register a compile-time TriCore interrupt handler for a specific core (`Cpu0`..`Cpu5`)
/// and priority slot (`1..=255`), matching the Infineon iLLD `IFX_INTERRUPT` workflow.
///
/// The macro emits a strong global vector stub `_tricore_int_tc<core>_prio<prio>`
/// that overrides the weak default slot in `.inttab_tc<core>` (provided for `Cpu0`
/// by `bsp/common/tricore_inttab.inc` and for `Cpu1`..`Cpu5` by [`crate::tricore_inttab!`]).
///
/// # Forms
/// - `tricore_interrupt!(Cpu0, 10, my_handler);` — non-nested ISR stub (`svlcx` + `call` + `rslcx` + `rfe`) for an `extern "C" fn()`.
/// - `tricore_interrupt!(nested, Cpu1, 10, my_handler);` — preemptible nested ISR stub (`bisr 10` + `call` + `rslcx` + `rfe`) matching iLLD `IFX_INTERRUPT`.
/// - `tricore_interrupt!(native, Cpu0, 10, my_native_isr);` — direct jump (`j`) to a native `unsafe extern "tricore-interrupt" fn()`.
///
/// # Safety
/// - `$prio` must be an integer literal in `1..=255` (enforced at compile time).
/// - `$handler` must never unwind across the hardware interrupt boundary.
/// - For secondary cores (`Cpu1`..`Cpu5`), the application must also instantiate
///   [`crate::tricore_inttab!`] for that core so the linker allocates `.inttab_tc<core>`.
#[macro_export]
macro_rules! tricore_interrupt {
    ($core:ident, $prio:literal, $handler:path $(,)?) => {
        const _: () = {
            assert!(
                ($prio as usize) >= 1 && ($prio as usize) <= 255,
                "TriCore interrupt priority (SRPN) must be in 1..=255"
            );
            let _: unsafe extern "C" fn() = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text._tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ",\"ax\",@progbits\n",
                ".globl _tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                "\n",
                ".p2align 1\n",
                "_tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ":\n",
                "svlcx\n",
                "call {handler}\n",
                "rslcx\n",
                "rfe\n",
            ),
            handler = sym $handler,
        );
    };
    (nested, $core:ident, $prio:literal, $handler:path $(,)?) => {
        const _: () = {
            assert!(
                ($prio as usize) >= 1 && ($prio as usize) <= 255,
                "TriCore interrupt priority (SRPN) must be in 1..=255"
            );
            let _: unsafe extern "C" fn() = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text._tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ",\"ax\",@progbits\n",
                ".globl _tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                "\n",
                ".p2align 1\n",
                "_tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ":\n",
                "bisr ",
                stringify!($prio),
                "\n",
                "call {handler}\n",
                "rslcx\n",
                "rfe\n",
            ),
            handler = sym $handler,
        );
    };
    (native, $core:ident, $prio:literal, $handler:path $(,)?) => {
        const _: () = {
            assert!(
                ($prio as usize) >= 1 && ($prio as usize) <= 255,
                "TriCore interrupt priority (SRPN) must be in 1..=255"
            );
            let _: unsafe extern "tricore-interrupt" fn() = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".section .text._tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ",\"ax\",@progbits\n",
                ".globl _tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                "\n",
                ".p2align 1\n",
                "_tricore_int_tc",
                $crate::__tricore_core_index!($core),
                "_prio",
                stringify!($prio),
                ":\n",
                "j {handler}\n",
            ),
            handler = sym $handler,
        );
    };
}

/// Emit a static 8192-byte-aligned interrupt vector table (`.inttab_tc<N>`) for
/// a secondary TriCore core (`Cpu1`..`Cpu5`).
///
/// Single-core applications do not need to invoke this macro: the BSP linker
/// scripts default `__INTTAB_CPU1..5` to `__INTTAB_CPU0` with zero Flash
/// overhead when secondary-core sections are empty. Multi-core applications
/// that route interrupts to `Cpu1`..`Cpu5` invoke `tricore_inttab!(Cpu1);` once
/// and then bind individual priority slots with [`crate::tricore_interrupt!`].
#[macro_export]
macro_rules! tricore_inttab {
    ($core:ident) => {
        core::arch::global_asm!(concat!(
            ".macro _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_weak prio\n",
            "\t.weak _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_prio\\prio\n",
            ".endm\n",
            ".macro _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_slot prio\n",
            "\t.p2align 5\n",
            "\tj _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_prio\\prio\n",
            ".endm\n",
            ".macro _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_label prio\n",
            "_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_prio\\prio:\n",
            ".endm\n",
            ".macro _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 pfx, op\n",
            "\t\\op \\pfx\\()0\n",
            "\t\\op \\pfx\\()1\n",
            "\t\\op \\pfx\\()2\n",
            "\t\\op \\pfx\\()3\n",
            "\t\\op \\pfx\\()4\n",
            "\t\\op \\pfx\\()5\n",
            "\t\\op \\pfx\\()6\n",
            "\t\\op \\pfx\\()7\n",
            "\t\\op \\pfx\\()8\n",
            "\t\\op \\pfx\\()9\n",
            ".endm\n",
            ".macro _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_all255 op\n",
            "\t\\op 1\n\t\\op 2\n\t\\op 3\n\t\\op 4\n\t\\op 5\n",
            "\t\\op 6\n\t\\op 7\n\t\\op 8\n\t\\op 9\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 1, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 2, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 3, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 4, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 5, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 6, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 7, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 8, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 9, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 10, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 11, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 12, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 13, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 14, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 15, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 16, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 17, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 18, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 19, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 20, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 21, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 22, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 23, \\op\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_row10 24, \\op\n",
            "\t\\op 250\n\t\\op 251\n\t\\op 252\n\t\\op 253\n\t\\op 254\n\t\\op 255\n",
            ".endm\n",
            ".section .inttab_tc",
            $crate::__tricore_core_index!($core),
            ",\"ax\",@progbits\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_all255 _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_weak\n",
            "\t.p2align 13\n",
            "_tricore_inttab_tc",
            $crate::__tricore_core_index!($core),
            ":\n",
            "\t.p2align 5\n",
            "\tj _default_int_handler\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_all255 _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_slot\n",
            "\t.p2align 5\n",
            "\t.p2align 1\n",
            "\t_tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_all255 _tricore_int_tc",
            $crate::__tricore_core_index!($core),
            "_label\n",
            "\tj _default_int_handler\n",
        ));
    };
}
