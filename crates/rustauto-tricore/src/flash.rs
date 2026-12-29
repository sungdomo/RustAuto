//! `#![no_std]` DMU / FSI Flash driver for Infineon AURIX TC3xx (TC1.6.2) and
//! AURIX TC4xx (TC1.8).
//!
//! All critical flash command sequences are placed in `.pspr.flash`
//! (`#[unsafe(link_section = ".pspr.flash")]` on target builds, linked into
//! `.pspr_code` in `PSPR0`) and marked `#[inline(never)]` so that code never
//! fetches instructions from the Program Flash bank being erased or programmed.
//!
//! Register-protection transitions use [`crate::endinit::tc3xx::SafetyEndinitGuard`]
//! on TC3xx and [`crate::endinit::tc4xx::ProtConfigGuard`] on TC4xx. Every
//! hardware status poll uses a bounded loop budget to prevent infinite hangs on
//! bus or flash errors.

use core::ptr::{read_volatile, write_volatile};

use crate::endinit::{
    EndinitError,
    tc3xx::{self as endinit_tc3, SCU_WDTSCON0},
    tc4xx::{self as prot_tc4, SMM_PROTSE},
};
use crate::{dsync, isync};

/// Default AURIX TC3xx/TC4xx DMU register block base address (`0xF804_0000`).
pub const DMU_BASE: usize = 0xF804_0000;

/// Default AURIX TC3xx DMU command sequence base address (`0xAF00_0000`).
pub const TC3XX_DMU_CMD_BASE: usize = 0xAF00_0000;

/// Default AURIX TC4xx DMU command sequence base address (`0xAE00_0000`).
pub const TC4XX_DMU_CMD_BASE: usize = 0xAE00_0000;

/// `DMU_HF_STATUS` offset from [`DMU_BASE`] (`0x0010`).
pub const DMU_HF_STATUS_OFFSET: usize = 0x0010;

/// `DMU_HF_CONTROL` offset from [`DMU_BASE`] (`0x0014`).
pub const DMU_HF_CONTROL_OFFSET: usize = 0x0014;

/// `DMU_HF_OPERATION` offset from [`DMU_BASE`] (`0x0018`).
pub const DMU_HF_OPERATION_OFFSET: usize = 0x0018;

/// `DMU_HF_ERRSR` offset from [`DMU_BASE`] (`0x0034`).
pub const DMU_HF_ERRSR_OFFSET: usize = 0x0034;

/// `DMU_HF_STATUS` busy mask covering `D0BUSY`, `D1BUSY`, and `P0BUSY..P5BUSY`.
pub const DMU_STATUS_BUSY_MASK: u32 = 0x0000_00FF;

/// `DMU_HF_ERRSR.OPER` (Flash Operation Error, bit 0).
pub const DMU_ERRSR_OPER: u32 = 1 << 0;

/// `DMU_HF_ERRSR.SQER` (Command Sequence Error, bit 1).
pub const DMU_ERRSR_SQER: u32 = 1 << 1;

/// `DMU_HF_ERRSR.PROER` (Protection Error, bit 2).
pub const DMU_ERRSR_PROER: u32 = 1 << 2;

/// `DMU_HF_ERRSR.PVER` (Program Verify Error, bit 3).
pub const DMU_ERRSR_PVER: u32 = 1 << 3;

/// `DMU_HF_ERRSR.EVER` (Erase Verify Error, bit 4).
pub const DMU_ERRSR_EVER: u32 = 1 << 4;

/// Program Flash logical sector size (`16 KiB`).
pub const PFLASH_SECTOR_SIZE: usize = 16 * 1024;

/// Program Flash page size (`32` bytes).
pub const PFLASH_PAGE_SIZE: usize = 32;

/// Data Flash logical sector size (`4 KiB`).
pub const DFLASH_SECTOR_SIZE: usize = 4 * 1024;

/// Data Flash page size (`8` bytes).
pub const DFLASH_PAGE_SIZE: usize = 8;

/// UCB sector size (`512` bytes).
pub const UCB_SECTOR_SIZE: usize = 512;

/// UCB page size (`8` bytes).
pub const UCB_PAGE_SIZE: usize = 8;

/// Maximum number of `UCB_SWAP` marker entries (`16`).
pub const UCB_SWAP_ENTRY_COUNT: usize = 16;

/// `UCB_SWAP` `MARKERL` value for Bank A (Standard address map).
pub const SWAP_MARKER_BANK_A: u32 = 0x0000_0055;

/// `UCB_SWAP` `MARKERL` value for Bank B (Alternate address map).
pub const SWAP_MARKER_BANK_B: u32 = 0x0000_00AA;

/// `UCB` confirmation code: UNLOCKED (`0x4321_1234`).
pub const UCB_CONFIRMATION_UNLOCKED: u32 = 0x4321_1234;

/// `UCB` confirmation code: CONFIRMED (`0x57B5_327F`).
pub const UCB_CONFIRMATION_CONFIRMED: u32 = 0x57B5_327F;

/// Default bounded polling budget for DMU flash operations.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 500_000;

/// DMU command sequence offset `0x5554` (Clear Status / Enter Page Mode).
pub const CMD_OFF_5554: usize = 0x5554;
/// DMU command sequence offset `0x55F0` (Load Page lower 32-bit word).
pub const CMD_OFF_55F0: usize = 0x55F0;
/// DMU command sequence offset `0x55F4` (Load Page upper 32-bit word).
pub const CMD_OFF_55F4: usize = 0x55F4;
/// DMU command sequence offset `0xAA50` (Command Cycle 1 / Address).
pub const CMD_OFF_AA50: usize = 0xAA50;
/// DMU command sequence offset `0xAA58` (Command Cycle 2 / Sector Count).
pub const CMD_OFF_AA58: usize = 0xAA58;
/// DMU command sequence offset `0xAAA8` (Command Cycle 3 / Execute).
pub const CMD_OFF_AAA8: usize = 0xAAA8;

/// AURIX silicon family selector for DMU register protection and UCB layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmuFamily {
    /// AURIX TC3xx (TC1.6.2) using Safety `ENDINIT` (`SCU_WDTSCON0`).
    Tc3xx,
    /// AURIX TC4xx (TC1.8) using per-module `PROT` (`ProtState::Config` / `Run`).
    Tc4xx,
}

/// Target flash memory region for erase and alignment checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashRegion {
    /// Program Flash (`16 KiB` sectors, `32`-byte pages).
    Pflash,
    /// Data Flash (`4 KiB` sectors, `8`-byte pages).
    Dflash,
    /// User Configuration Block (`512`-byte sectors, `8`-byte pages).
    Ucb,
}

impl FlashRegion {
    /// Return the logical sector size in bytes for this region.
    #[must_use]
    pub const fn sector_size(self) -> usize {
        match self {
            Self::Pflash => PFLASH_SECTOR_SIZE,
            Self::Dflash => DFLASH_SECTOR_SIZE,
            Self::Ucb => UCB_SECTOR_SIZE,
        }
    }

    /// Return the program page size in bytes for this region.
    #[must_use]
    pub const fn page_size(self) -> usize {
        match self {
            Self::Pflash => PFLASH_PAGE_SIZE,
            Self::Dflash => DFLASH_PAGE_SIZE,
            Self::Ucb => UCB_PAGE_SIZE,
        }
    }
}

/// Active SOTA program flash bank selected via `UCB_SWAP`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapBank {
    /// Standard address map (Bank A, `0x55`).
    BankA = SWAP_MARKER_BANK_A,
    /// Alternate address map (Bank B, `0xAA`).
    BankB = SWAP_MARKER_BANK_B,
}

impl SwapBank {
    /// Return the opposite bank (`BankA <-> BankB`).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::BankA => Self::BankB,
            Self::BankB => Self::BankA,
        }
    }
}

/// Typed hardware and validation errors returned by [`DmuFlash`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashError {
    /// Target address is outside the valid region or zero.
    InvalidAddress,
    /// Target address does not satisfy sector or page alignment requirements.
    UnalignedAddress,
    /// Requested byte length or entry index is invalid.
    InvalidLength,
    /// Requested sector count is zero or exceeds hardware limits.
    InvalidSectorCount,
    /// `DMU_HF_STATUS` remained busy beyond the bounded polling budget.
    Timeout,
    /// `DMU_HF_ERRSR.SQER`: invalid DMU command sequence.
    SequenceError,
    /// `DMU_HF_ERRSR.PROER`: write/erase protection violation.
    ProtectionError,
    /// `DMU_HF_ERRSR.OPER`: internal flash operation error.
    OperationError,
    /// `DMU_HF_ERRSR.PVER`: hardware program verify error.
    ProgramVerifyError,
    /// `DMU_HF_ERRSR.EVER`: hardware erase verify error.
    EraseVerifyError,
    /// Software readback verification detected a byte mismatch.
    VerifyMismatch {
        /// Byte offset where the first mismatch occurred.
        offset: usize,
        /// Expected byte value.
        expected: u8,
        /// Actual byte value read from flash.
        actual: u8,
    },
    /// Register-protection unlock or re-lock failed.
    EndinitFailed(EndinitError),
}

/// Decode `DMU_HF_ERRSR` bits into a typed [`FlashError`].
pub const fn decode_errsr(errsr: u32) -> Result<(), FlashError> {
    if (errsr & DMU_ERRSR_SQER) != 0 {
        return Err(FlashError::SequenceError);
    }
    if (errsr & DMU_ERRSR_PROER) != 0 {
        return Err(FlashError::ProtectionError);
    }
    if (errsr & DMU_ERRSR_OPER) != 0 {
        return Err(FlashError::OperationError);
    }
    if (errsr & DMU_ERRSR_PVER) != 0 {
        return Err(FlashError::ProgramVerifyError);
    }
    if (errsr & DMU_ERRSR_EVER) != 0 {
        return Err(FlashError::EraseVerifyError);
    }
    Ok(())
}

/// Compute IEEE 802.3 CRC-32 (reflected polynomial `0xEDB8_8320`) over 32-bit
/// little-endian words.
#[must_use]
const fn crc32_words(words: &[u32]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut i = 0;
    while i < words.len() {
        let bytes = words[i].to_le_bytes();
        let mut b = 0;
        while b < 4 {
            crc ^= bytes[b] as u32;
            let mut bit = 0;
            while bit < 8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
                bit += 1;
            }
            b += 1;
        }
        i += 1;
    }
    !crc
}

/// Build a 512-byte `UCB_SWAP` image selecting `bank` at slot `entry_index`
/// (`0..16`) for a block located at `ucb_addr`.
///
/// The image uses `UCB_CONFIRMATION_UNLOCKED` for the block confirmation word
/// (preventing accidental permanent UCB lockout) and writes a valid IEEE 802.3
/// CRC-32 + inverted CRC-32 at `0x1E8..0x1F0`.
///
/// # Errors
/// Returns [`FlashError::InvalidLength`] if `entry_index >= UCB_SWAP_ENTRY_COUNT`.
pub fn build_ucb_swap_image(
    family: DmuFamily,
    ucb_addr: u32,
    bank: SwapBank,
    entry_index: usize,
) -> Result<[u8; UCB_SECTOR_SIZE], FlashError> {
    if entry_index >= UCB_SWAP_ENTRY_COUNT {
        return Err(FlashError::InvalidLength);
    }
    let mut buf = [0u8; UCB_SECTOR_SIZE];
    let entry_addr = ucb_addr.wrapping_add((entry_index as u32) * 16);
    let off = entry_index * 16;

    buf[off..off + 4].copy_from_slice(&(bank as u32).to_le_bytes());
    buf[off + 4..off + 8].copy_from_slice(&entry_addr.to_le_bytes());
    buf[off + 8..off + 12].copy_from_slice(&UCB_CONFIRMATION_CONFIRMED.to_le_bytes());
    buf[off + 12..off + 16].copy_from_slice(&entry_addr.wrapping_add(8).to_le_bytes());

    let sal = match family {
        DmuFamily::Tc3xx => 0,
        DmuFamily::Tc4xx => {
            buf[0x120..0x124].copy_from_slice(&ucb_addr.to_le_bytes());
            ucb_addr
        }
    };

    let mut crc_input = [0u32; 1 + UCB_SWAP_ENTRY_COUNT * 4 + 8];
    crc_input[0] = sal;
    let mut i = 0;
    while i < UCB_SWAP_ENTRY_COUNT {
        let eoff = i * 16;
        let base = 1 + i * 4;
        crc_input[base] =
            u32::from_le_bytes([buf[eoff], buf[eoff + 1], buf[eoff + 2], buf[eoff + 3]]);
        crc_input[base + 1] =
            u32::from_le_bytes([buf[eoff + 4], buf[eoff + 5], buf[eoff + 6], buf[eoff + 7]]);
        crc_input[base + 2] =
            u32::from_le_bytes([buf[eoff + 8], buf[eoff + 9], buf[eoff + 10], buf[eoff + 11]]);
        crc_input[base + 3] = u32::from_le_bytes([
            buf[eoff + 12],
            buf[eoff + 13],
            buf[eoff + 14],
            buf[eoff + 15],
        ]);
        i += 1;
    }
    let crc = crc32_words(&crc_input);
    buf[0x1E8..0x1EC].copy_from_slice(&crc.to_le_bytes());
    buf[0x1EC..0x1F0].copy_from_slice(&(!crc).to_le_bytes());
    buf[0x1F0..0x1F4].copy_from_slice(&UCB_CONFIRMATION_UNLOCKED.to_le_bytes());
    Ok(buf)
}

/// AURIX TC3xx / TC4xx DMU/FSI runtime Flash driver.
#[derive(Clone, Copy, Debug)]
pub struct DmuFlash {
    family: DmuFamily,
    dmu_base: usize,
    cmd_base: usize,
    prot_addr: usize,
}

impl DmuFlash {
    /// Construct a DMU flash driver for AURIX TC3xx silicon defaults.
    #[must_use]
    pub const fn new_tc3xx() -> Self {
        Self {
            family: DmuFamily::Tc3xx,
            dmu_base: DMU_BASE,
            cmd_base: TC3XX_DMU_CMD_BASE,
            prot_addr: SCU_WDTSCON0,
        }
    }

    /// Construct a DMU flash driver for AURIX TC4xx silicon defaults.
    #[must_use]
    pub const fn new_tc4xx() -> Self {
        Self {
            family: DmuFamily::Tc4xx,
            dmu_base: DMU_BASE,
            cmd_base: TC4XX_DMU_CMD_BASE,
            prot_addr: SMM_PROTSE,
        }
    }

    /// Construct a DMU flash driver with explicit MMIO base addresses (useful
    /// for custom memory windows or host mock-MMIO testing).
    #[must_use]
    pub const fn with_bases(
        family: DmuFamily,
        dmu_base: usize,
        cmd_base: usize,
        prot_addr: usize,
    ) -> Self {
        Self {
            family,
            dmu_base,
            cmd_base,
            prot_addr,
        }
    }

    /// Return the configured AURIX family.
    #[must_use]
    pub const fn family(&self) -> DmuFamily {
        self.family
    }

    /// Read `DMU_HF_STATUS`.
    ///
    /// # Safety
    /// `self.dmu_base` must point to a valid mapped DMU register block.
    #[inline(always)]
    pub unsafe fn status(&self) -> u32 {
        unsafe { read_volatile((self.dmu_base + DMU_HF_STATUS_OFFSET) as *const u32) }
    }

    /// Read `DMU_HF_ERRSR`.
    ///
    /// # Safety
    /// `self.dmu_base` must point to a valid mapped DMU register block.
    #[inline(always)]
    pub unsafe fn error_status(&self) -> u32 {
        unsafe { read_volatile((self.dmu_base + DMU_HF_ERRSR_OFFSET) as *const u32) }
    }

    /// Issue the DMU `Clear Status` command (`0xFA` to `cmd_base + 0x5554`).
    ///
    /// # Safety
    /// `self.cmd_base` must point to the valid DMU command sequence window.
    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    pub unsafe fn clear_status(&self) {
        unsafe {
            write_volatile((self.cmd_base + CMD_OFF_5554) as *mut u32, 0x0000_00FA);
            dsync();
        }
    }

    /// Poll `DMU_HF_STATUS` until all flash banks are idle, bounded by
    /// `timeout_loops`, then inspect `DMU_HF_ERRSR` for hardware errors.
    ///
    /// # Safety
    /// `self.dmu_base` must point to a valid mapped DMU register block.
    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    pub unsafe fn wait_ready(&self, timeout_loops: u32) -> Result<(), FlashError> {
        let mut remaining = timeout_loops;
        loop {
            let st = unsafe { self.status() };
            if (st & DMU_STATUS_BUSY_MASK) == 0 {
                break;
            }
            if remaining == 0 {
                return Err(FlashError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        let errsr = unsafe { self.error_status() };
        decode_errsr(errsr)
    }

    /// Erase `sector_count` consecutive logical sectors starting at `addr` in
    /// `region` using the RAM-resident DMU Erase Logical Sector Range sequence.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege.
    /// - On silicon, this function executes from `.pspr_code`; the caller must
    ///   ensure no other core or ISR fetches from the target flash bank during
    ///   the erase operation.
    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    pub unsafe fn erase_logical_sectors(
        &self,
        region: FlashRegion,
        addr: u32,
        sector_count: u32,
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(addr as usize).is_multiple_of(region.sector_size()) {
            return Err(FlashError::UnalignedAddress);
        }
        if sector_count == 0 || sector_count > 64 {
            return Err(FlashError::InvalidSectorCount);
        }

        unsafe {
            self.clear_status();
            write_volatile((self.cmd_base + CMD_OFF_AA50) as *mut u32, addr);
            write_volatile((self.cmd_base + CMD_OFF_AA58) as *mut u32, sector_count);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_0080);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_0050);
            dsync();
            isync();
            self.wait_ready(timeout_loops)
        }
    }

    /// Program a single 32-byte Program Flash page at `addr` using the
    /// RAM-resident DMU Enter Page Mode + Load Page + Write Page sequence.
    ///
    /// # Safety
    /// - `addr` must be a valid erased 32-byte-aligned PFLASH address.
    /// - No core or ISR may fetch instructions from the target PFLASH bank
    ///   while programming is in progress.
    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    pub unsafe fn program_pflash_page(
        &self,
        addr: u32,
        data: &[u8; PFLASH_PAGE_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(addr as usize).is_multiple_of(PFLASH_PAGE_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }

        unsafe {
            self.clear_status();
            // Enter Page Mode for PFLASH (0x50).
            write_volatile((self.cmd_base + CMD_OFF_5554) as *mut u32, 0x0000_0050);
            dsync();

            // Load 4 x 64-bit double-words (32 bytes total).
            let mut offset = 0;
            while offset < PFLASH_PAGE_SIZE {
                let lo = u32::from_le_bytes([
                    data[offset],
                    data[offset + 1],
                    data[offset + 2],
                    data[offset + 3],
                ]);
                let hi = u32::from_le_bytes([
                    data[offset + 4],
                    data[offset + 5],
                    data[offset + 6],
                    data[offset + 7],
                ]);
                write_volatile((self.cmd_base + CMD_OFF_55F0) as *mut u32, lo);
                write_volatile((self.cmd_base + CMD_OFF_55F4) as *mut u32, hi);
                dsync();
                offset += 8;
            }

            // Write Page command sequence.
            write_volatile((self.cmd_base + CMD_OFF_AA50) as *mut u32, addr);
            write_volatile((self.cmd_base + CMD_OFF_AA58) as *mut u32, 0x0000_0000);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_00A0);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_00AA);
            dsync();
            isync();
            self.wait_ready(timeout_loops)
        }
    }

    /// Program a single 8-byte Data Flash or UCB page at `addr` using the
    /// RAM-resident DMU Enter Page Mode (`0x5D`) + Load Page + Write Page sequence.
    ///
    /// # Safety
    /// `addr` must be a valid erased 8-byte-aligned DFLASH or UCB address.
    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    pub unsafe fn program_dflash_page(
        &self,
        addr: u32,
        data: &[u8; DFLASH_PAGE_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(addr as usize).is_multiple_of(DFLASH_PAGE_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }

        let lo = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let hi = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);

        unsafe {
            self.clear_status();
            // Enter Page Mode for DFLASH/UCB (0x5D).
            write_volatile((self.cmd_base + CMD_OFF_5554) as *mut u32, 0x0000_005D);
            dsync();
            write_volatile((self.cmd_base + CMD_OFF_55F0) as *mut u32, lo);
            write_volatile((self.cmd_base + CMD_OFF_55F4) as *mut u32, hi);
            dsync();

            // Write Page command sequence.
            write_volatile((self.cmd_base + CMD_OFF_AA50) as *mut u32, addr);
            write_volatile((self.cmd_base + CMD_OFF_AA58) as *mut u32, 0x0000_0000);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_00A0);
            write_volatile((self.cmd_base + CMD_OFF_AAA8) as *mut u32, 0x0000_00AA);
            dsync();
            isync();
            self.wait_ready(timeout_loops)
        }
    }

    /// Verify that `len` bytes starting at `addr` match `expected`.
    ///
    /// # Safety
    /// `addr..addr + len` must be readable memory (e.g. mapped PFLASH/DFLASH).
    pub unsafe fn verify_bytes(&self, addr: usize, expected: &[u8]) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        let mut i = 0;
        while i < expected.len() {
            let actual = unsafe { read_volatile((addr + i) as *const u8) };
            if actual != expected[i] {
                return Err(FlashError::VerifyMismatch {
                    offset: i,
                    expected: expected[i],
                    actual,
                });
            }
            i += 1;
        }
        Ok(())
    }

    /// Verify that `len` bytes starting at `addr` are in the erased state (`0x00`
    /// on AURIX PFLASH/DFLASH ECC-erased cells).
    ///
    /// # Safety
    /// `addr..addr + len` must be readable flash memory.
    pub unsafe fn verify_erased(&self, addr: usize, len: usize) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        let mut i = 0;
        while i < len {
            let actual = unsafe { read_volatile((addr + i) as *const u8) };
            if actual != 0x00 {
                return Err(FlashError::VerifyMismatch {
                    offset: i,
                    expected: 0x00,
                    actual,
                });
            }
            i += 1;
        }
        Ok(())
    }

    /// Erase and program a 512-byte UCB sector at `ucb_addr` while holding the
    /// family-appropriate register protection guard (`SafetyEndinitGuard` on
    /// TC3xx or `ProtConfigGuard` on TC4xx).
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege and ensure `ucb_addr` is a valid
    ///   512-byte aligned UCB block address.
    /// - `image` must contain valid UCB contents (including confirmation word
    ///   and CRC-32) to avoid bricking the ECU on reset.
    pub unsafe fn program_ucb_sector(
        &self,
        ucb_addr: u32,
        image: &[u8; UCB_SECTOR_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if ucb_addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(ucb_addr as usize).is_multiple_of(UCB_SECTOR_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }

        match self.family {
            DmuFamily::Tc3xx => {
                unsafe {
                    endinit_tc3::try_write_endinit(
                        self.prot_addr,
                        false,
                        endinit_tc3::DEFAULT_TIMEOUT_LOOPS,
                    )
                    .map_err(FlashError::EndinitFailed)?;
                }
                let res = unsafe { self.erase_and_write_ucb_pages(ucb_addr, image, timeout_loops) };
                let relock = unsafe {
                    endinit_tc3::try_write_endinit(
                        self.prot_addr,
                        true,
                        endinit_tc3::DEFAULT_TIMEOUT_LOOPS,
                    )
                    .map_err(FlashError::EndinitFailed)
                };
                res.and(relock)
            }
            DmuFamily::Tc4xx => {
                let _guard = unsafe { prot_tc4::ProtConfigGuard::unlock(self.prot_addr) };
                unsafe { self.erase_and_write_ucb_pages(ucb_addr, image, timeout_loops) }
            }
        }
    }

    #[cfg_attr(not(test), unsafe(link_section = ".pspr.flash"))]
    #[inline(never)]
    unsafe fn erase_and_write_ucb_pages(
        &self,
        ucb_addr: u32,
        image: &[u8; UCB_SECTOR_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        unsafe {
            self.erase_logical_sectors(FlashRegion::Ucb, ucb_addr, 1, timeout_loops)?;
            let mut offset = 0;
            while offset < UCB_SECTOR_SIZE {
                let page = [
                    image[offset],
                    image[offset + 1],
                    image[offset + 2],
                    image[offset + 3],
                    image[offset + 4],
                    image[offset + 5],
                    image[offset + 6],
                    image[offset + 7],
                ];
                self.program_dflash_page(ucb_addr + offset as u32, &page, timeout_loops)?;
                offset += UCB_PAGE_SIZE;
            }
        }
        Ok(())
    }

    /// Execute an atomic A/B bank swap update by writing `UCB_SWAP_COPY` first
    /// and then `UCB_SWAP_ORIG`, ensuring power-fail resilience across resets.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege and ensure the inactive target
    ///   bank already contains a valid bootable image before triggering a reset.
    /// - `ucb_orig_addr` and `ucb_copy_addr` must be valid 512-byte aligned
    ///   `UCB_SWAP_ORIG` and `UCB_SWAP_COPY` addresses for [`Self::family`].
    pub unsafe fn update_ucb_swap(
        &self,
        target_bank: SwapBank,
        ucb_orig_addr: u32,
        ucb_copy_addr: u32,
        entry_index: usize,
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if ucb_orig_addr == ucb_copy_addr {
            return Err(FlashError::InvalidAddress);
        }
        let copy_img = build_ucb_swap_image(self.family, ucb_copy_addr, target_bank, entry_index)?;
        let orig_img = build_ucb_swap_image(self.family, ucb_orig_addr, target_bank, entry_index)?;

        // Update COPY first so any power loss before ORIG finishes falls back cleanly.
        unsafe {
            self.program_ucb_sector(ucb_copy_addr, &copy_img, timeout_loops)?;
            self.program_ucb_sector(ucb_orig_addr, &orig_img, timeout_loops)?;
        }
        Ok(())
    }
}
