//! `#![no_std]` FACI (Flash Application Command Interface) Flash driver for
//! Renesas RH850/U2x (G4MH / U2A / U2B).
//!
//! All critical FACI command sequences are placed in `.ram_code.flash`
//! (`#[unsafe(link_section = ".ram_code.flash")]` on target builds, linked into
//! `.ram_code` in `LOCAL_RAM`) and marked `#[inline(never)]` so that the core
//! never fetches instructions from Code Flash while FACI is in Program/Erase
//! (P/E) mode.
//!
//! Every hardware status poll (`FSTATR.FRDY`, `FENTRYR` mode transitions) is
//! guarded by a bounded polling budget to prevent infinite hangs on bus or
//! flash errors.

use core::ptr::{read_volatile, write_volatile};

use crate::{syncm, syncp};

/// Default RH850/U2x FACI control register block base address (`0xFFA1_0000`).
pub const FACI_REG_BASE: usize = 0xFFA1_0000;

/// Default RH850/U2x FACI Command Issuing Area base address (`0xFFA2_0000`).
pub const FACI_CMD_AREA: usize = 0xFFA2_0000;

/// `FASTAT` (Flash Access Status Register) offset (`0x0010`).
pub const FACI_FASTAT_OFFSET: usize = 0x0010;

/// `FSADDR` (Flash Start Address Register) offset (`0x0030`).
pub const FACI_FSADDR_OFFSET: usize = 0x0030;

/// `FEADDR` (Flash End Address Register) offset (`0x0034`).
pub const FACI_FEADDR_OFFSET: usize = 0x0034;

/// `FSTATR` (Flash Status Register) offset (`0x0080`).
pub const FACI_FSTATR_OFFSET: usize = 0x0080;

/// `FENTRYR` (Flash P/E Mode Entry Register) offset (`0x0084`).
pub const FACI_FENTRYR_OFFSET: usize = 0x0084;

/// `FENTRYR` write-key upper byte (`0xAA00`).
pub const FENTRYR_KEY: u16 = 0xAA00;

/// `FENTRYR` value for Read Mode (`0x0000`).
pub const FENTRYR_READ_MODE: u16 = 0x0000;

/// `FENTRYR` value for Code Flash P/E Mode (`0x0001`).
pub const FENTRYR_CODE_PE: u16 = 0x0001;

/// `FENTRYR` value for Data Flash P/E Mode (`0x0080`).
pub const FENTRYR_DATA_PE: u16 = 0x0080;

/// `FSTATR.FRDY` (Flash Ready Flag, bit 15: `1` = ready, `0` = busy).
pub const FSTATR_FRDY: u32 = 1 << 15;

/// `FSTATR.ILGLERR` (Illegal Command Error Flag, bit 14).
pub const FSTATR_ILGLERR: u32 = 1 << 14;

/// `FSTATR.ERSERR` (Erasure Error Flag, bit 13).
pub const FSTATR_ERSERR: u32 = 1 << 13;

/// `FSTATR.PRGERR` (Programming Error Flag, bit 12).
pub const FSTATR_PRGERR: u32 = 1 << 12;

/// `FSTATR.DBFULL` (Data Buffer Full Flag, bit 10).
pub const FSTATR_DBFULL: u32 = 1 << 10;

/// `FSTATR.CMDLK` / `FASTAT.CMDLK` (Command Lock bit, bit 4).
pub const FACI_CMDLK: u32 = 1 << 4;

/// FACI Status Clear command byte (`0x50`).
pub const FACI_CMD_STATUS_CLEAR: u8 = 0x50;

/// FACI Forced Stop command byte (`0xB3`).
pub const FACI_CMD_FORCED_STOP: u8 = 0xB3;

/// FACI Block Erase command byte (`0x20`).
pub const FACI_CMD_BLOCK_ERASE: u8 = 0x20;

/// FACI Program command byte (`0xE8`).
pub const FACI_CMD_PROGRAM: u8 = 0xE8;

/// FACI Configuration Set command byte (`0x40`, used for Option Bytes / Dual-Map swap).
pub const FACI_CMD_CONFIG_SET: u8 = 0x40;

/// FACI Confirm / Execute command byte (`0xD0`).
pub const FACI_CMD_CONFIRM: u8 = 0xD0;

/// Code Flash minimum erase block alignment (`8 KiB`).
pub const CODE_FLASH_BLOCK_ALIGN: usize = 8 * 1024;

/// Code Flash programming unit (`256` bytes).
pub const CODE_FLASH_PAGE_SIZE: usize = 256;

/// Data Flash erase block size (`64` bytes).
pub const DATA_FLASH_BLOCK_SIZE: usize = 64;

/// Data Flash programming unit (`4` bytes).
pub const DATA_FLASH_WRITE_SIZE: usize = 4;

/// Default Data Flash start address on RH850/U2x (`0xFF20_0000`).
pub const RH850_DFLASH_BASE: u32 = 0xFF20_0000;

/// Default Option Byte (`OPBT0..OPBT7`) Configuration Setting Area base (`0xFF32_0080`).
pub const RH850_OPBT_BASE: u32 = 0xFF32_0080;

/// `OPBT3` Single-Map bit (bit 0: `1` = Single Map, `0` = Dual Map).
pub const OPBT3_SINGLE_MAP_BIT: u32 = 1 << 0;

/// `OPBT3` Active Bank bit (bit 1: `1` = Bank A active, `0` = Bank B active).
pub const OPBT3_BANK_A_ACTIVE_BIT: u32 = 1 << 1;

/// Default bounded polling budget for FACI flash operations.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 500_000;

/// FACI Program/Erase mode selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeMode {
    /// Normal flash read mode.
    Read,
    /// Code Flash Program/Erase mode.
    CodeFlashPe,
    /// Data Flash Program/Erase mode.
    DataFlashPe,
}

impl PeMode {
    /// Return the `FENTRYR` mode value (without key).
    #[must_use]
    pub const fn fentryr_bits(self) -> u16 {
        match self {
            Self::Read => FENTRYR_READ_MODE,
            Self::CodeFlashPe => FENTRYR_CODE_PE,
            Self::DataFlashPe => FENTRYR_DATA_PE,
        }
    }
}

/// Active Code Flash bank in RH850/U2x Dual-Map mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualMapBank {
    /// Bank A mapped to `0x0000_0000`.
    BankA,
    /// Bank B mapped to `0x0000_0000`.
    BankB,
}

impl DualMapBank {
    /// Return the opposite bank (`BankA <-> BankB`).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::BankA => Self::BankB,
            Self::BankB => Self::BankA,
        }
    }
}

/// Typed hardware and validation errors returned by [`FaciFlash`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashError {
    /// Target address is invalid for the requested operation.
    InvalidAddress,
    /// Target address does not satisfy block or page alignment requirements.
    UnalignedAddress,
    /// Requested length is invalid.
    InvalidLength,
    /// FACI remained busy beyond the bounded polling budget.
    Timeout,
    /// `FSTATR.ILGLERR`: illegal command or address issued to FACI.
    IllegalCommand,
    /// `FSTATR.ERSERR`: flash block erase error.
    EraseError,
    /// `FSTATR.PRGERR`: flash programming error.
    ProgramError,
    /// `FASTAT.CMDLK` / `FSTATR.CMDLK`: FACI entered command-locked state.
    CommandLocked,
    /// `FENTRYR` did not transition to the requested P/E or Read mode.
    ModeSwitchFailed,
    /// Software readback verification detected a byte mismatch.
    VerifyMismatch {
        /// Byte offset where the first mismatch occurred.
        offset: usize,
        /// Expected byte value.
        expected: u8,
        /// Actual byte value read from flash.
        actual: u8,
    },
}

/// Decode `FSTATR` and `FASTAT` error flags into a typed [`FlashError`].
pub const fn decode_faci_status(fstatr: u32, fastat: u32) -> Result<(), FlashError> {
    if (fstatr & FSTATR_ILGLERR) != 0 {
        return Err(FlashError::IllegalCommand);
    }
    if (fstatr & FSTATR_ERSERR) != 0 {
        return Err(FlashError::EraseError);
    }
    if (fstatr & FSTATR_PRGERR) != 0 {
        return Err(FlashError::ProgramError);
    }
    if ((fstatr | fastat) & FACI_CMDLK) != 0 {
        return Err(FlashError::CommandLocked);
    }
    Ok(())
}

/// Compute updated `OPBT0..OPBT7` words with Dual-Map enabled and `target_bank`
/// selected as the active boot bank.
#[must_use]
pub const fn encode_dual_map_opbt(current_opbt: &[u32; 8], target_bank: DualMapBank) -> [u32; 8] {
    let mut updated = *current_opbt;
    updated[3] &= !OPBT3_SINGLE_MAP_BIT;
    match target_bank {
        DualMapBank::BankA => updated[3] |= OPBT3_BANK_A_ACTIVE_BIT,
        DualMapBank::BankB => updated[3] &= !OPBT3_BANK_A_ACTIVE_BIT,
    }
    updated
}

/// Renesas RH850/U2x FACI runtime Flash driver.
#[derive(Clone, Copy, Debug)]
pub struct FaciFlash {
    faci_base: usize,
    cmd_area: usize,
}

impl FaciFlash {
    /// Construct a FACI flash driver using default RH850/U2x silicon addresses.
    #[must_use]
    pub const fn new_u2x() -> Self {
        Self {
            faci_base: FACI_REG_BASE,
            cmd_area: FACI_CMD_AREA,
        }
    }

    /// Construct a FACI flash driver with explicit MMIO base addresses (useful
    /// for custom memory windows or host mock-MMIO testing).
    #[must_use]
    pub const fn with_bases(faci_base: usize, cmd_area: usize) -> Self {
        Self {
            faci_base,
            cmd_area,
        }
    }

    /// Read `FSTATR` (Flash Status Register).
    ///
    /// # Safety
    /// `self.faci_base` must point to a valid mapped FACI register block.
    #[inline(always)]
    pub unsafe fn status(&self) -> u32 {
        unsafe { read_volatile((self.faci_base + FACI_FSTATR_OFFSET) as *const u32) }
    }

    /// Read `FASTAT` (Flash Access Status Register).
    ///
    /// # Safety
    /// `self.faci_base` must point to a valid mapped FACI register block.
    #[inline(always)]
    pub unsafe fn access_status(&self) -> u32 {
        unsafe { read_volatile((self.faci_base + FACI_FASTAT_OFFSET) as *const u32) }
    }

    /// Poll `FSTATR.FRDY` until the FACI sequencer becomes ready, bounded by
    /// `timeout_loops`, then check `FSTATR` and `FASTAT` for errors.
    ///
    /// # Safety
    /// `self.faci_base` must point to a valid mapped FACI register block.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn wait_ready(&self, timeout_loops: u32) -> Result<(), FlashError> {
        let mut remaining = timeout_loops;
        loop {
            let fstatr = unsafe { self.status() };
            if (fstatr & FSTATR_FRDY) != 0 {
                let fastat = unsafe { self.access_status() };
                return decode_faci_status(fstatr, fastat);
            }
            if remaining == 0 {
                return Err(FlashError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    /// Switch FACI into `mode` (`Read`, `CodeFlashPe`, or `DataFlashPe`) via
    /// `FENTRYR` with bounded polling verification.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege.
    /// - When entering `CodeFlashPe`, execution must reside in `LOCAL_RAM`
    ///   (`.ram_code`) and interrupts whose handlers live in Code Flash must be
    ///   masked.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn set_pe_mode(&self, mode: PeMode, timeout_loops: u32) -> Result<(), FlashError> {
        let target = mode.fentryr_bits();
        let fentryr_ptr = (self.faci_base + FACI_FENTRYR_OFFSET) as *mut u16;
        unsafe {
            write_volatile(fentryr_ptr, FENTRYR_KEY | target);
            syncm();
            syncp();
            let mut remaining = timeout_loops;
            while (read_volatile(fentryr_ptr) & 0x00FF) != target {
                if remaining == 0 {
                    return Err(FlashError::ModeSwitchFailed);
                }
                remaining -= 1;
                core::hint::spin_loop();
            }
        }
        Ok(())
    }

    /// Issue the FACI Status Clear command (`0x50`) to clear error flags and
    /// release command lock.
    ///
    /// # Safety
    /// `self.cmd_area` must point to the valid FACI Command Issuing Area.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn clear_status(&self, timeout_loops: u32) -> Result<(), FlashError> {
        unsafe {
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_STATUS_CLEAR);
            syncm();
            self.wait_ready(timeout_loops)
        }
    }

    /// Issue the FACI Forced Stop command (`0xB3`) to abort an in-progress
    /// operation and return the sequencer to ready state.
    ///
    /// # Safety
    /// `self.cmd_area` must point to the valid FACI Command Issuing Area.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn forced_stop(&self, timeout_loops: u32) -> Result<(), FlashError> {
        unsafe {
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_FORCED_STOP);
            syncm();
            let mut remaining = timeout_loops;
            while (self.status() & FSTATR_FRDY) == 0 {
                if remaining == 0 {
                    return Err(FlashError::Timeout);
                }
                remaining -= 1;
                core::hint::spin_loop();
            }
        }
        Ok(())
    }

    /// Erase a single Code Flash block starting at `addr` (8 KiB aligned).
    ///
    /// Automatically enters `CodeFlashPe` mode, executes the RAM-resident
    /// `0x20` + `0xD0` FACI Block Erase sequence, and restores `Read` mode
    /// before returning.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege and mask Code Flash ISRs.
    /// - `addr` must not overlap the currently executing code unless executing
    ///   from `LOCAL_RAM` (`.ram_code`).
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn erase_code_flash_block(
        &self,
        addr: u32,
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if !(addr as usize).is_multiple_of(CODE_FLASH_BLOCK_ALIGN) {
            return Err(FlashError::UnalignedAddress);
        }
        unsafe {
            self.set_pe_mode(PeMode::CodeFlashPe, timeout_loops)?;
            let res = self.issue_block_erase(addr, timeout_loops);
            let exit = self.set_pe_mode(PeMode::Read, timeout_loops);
            res.and(exit)
        }
    }

    /// Erase a single 64-byte Data Flash block starting at `addr`.
    ///
    /// Automatically enters `DataFlashPe` mode, executes the RAM-resident
    /// `0x20` + `0xD0` FACI Block Erase sequence, and restores `Read` mode.
    ///
    /// # Safety
    /// Caller must hold supervisor privilege and ensure `addr` points to a
    /// valid 64-byte-aligned Data Flash block.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn erase_data_flash_block(
        &self,
        addr: u32,
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(addr as usize).is_multiple_of(DATA_FLASH_BLOCK_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }
        unsafe {
            self.set_pe_mode(PeMode::DataFlashPe, timeout_loops)?;
            let res = self.issue_block_erase(addr, timeout_loops);
            let exit = self.set_pe_mode(PeMode::Read, timeout_loops);
            res.and(exit)
        }
    }

    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    unsafe fn issue_block_erase(&self, addr: u32, timeout_loops: u32) -> Result<(), FlashError> {
        unsafe {
            write_volatile((self.faci_base + FACI_FSADDR_OFFSET) as *mut u32, addr);
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_BLOCK_ERASE);
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_CONFIRM);
            syncm();
            self.wait_ready(timeout_loops)
        }
    }

    /// Program a single 256-byte Code Flash page at `addr`.
    ///
    /// Automatically enters `CodeFlashPe` mode, issues the RAM-resident FACI
    /// Program command (`0xE8`, count = 128 halfwords, 128 x `u16` writes,
    /// `0xD0`), waits for completion, and restores `Read` mode.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege and mask Code Flash ISRs.
    /// - `addr` must be a valid erased 256-byte-aligned Code Flash address.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn program_code_flash_page(
        &self,
        addr: u32,
        data: &[u8; CODE_FLASH_PAGE_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if !(addr as usize).is_multiple_of(CODE_FLASH_PAGE_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }
        unsafe {
            self.set_pe_mode(PeMode::CodeFlashPe, timeout_loops)?;
            let res = self.issue_program_halfwords(addr, data, timeout_loops);
            let exit = self.set_pe_mode(PeMode::Read, timeout_loops);
            res.and(exit)
        }
    }

    /// Program a single 4-byte Data Flash word at `addr`.
    ///
    /// Automatically enters `DataFlashPe` mode, issues the RAM-resident FACI
    /// Program command (`0xE8`, count = 2 halfwords, 2 x `u16` writes, `0xD0`),
    /// waits for completion, and restores `Read` mode.
    ///
    /// # Safety
    /// Caller must hold supervisor privilege and ensure `addr` is a valid
    /// erased 4-byte-aligned Data Flash address.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn program_data_flash_word(
        &self,
        addr: u32,
        data: &[u8; DATA_FLASH_WRITE_SIZE],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        if addr == 0 {
            return Err(FlashError::InvalidAddress);
        }
        if !(addr as usize).is_multiple_of(DATA_FLASH_WRITE_SIZE) {
            return Err(FlashError::UnalignedAddress);
        }
        unsafe {
            self.set_pe_mode(PeMode::DataFlashPe, timeout_loops)?;
            let res = self.issue_program_halfwords(addr, data, timeout_loops);
            let exit = self.set_pe_mode(PeMode::Read, timeout_loops);
            res.and(exit)
        }
    }

    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    unsafe fn issue_program_halfwords(
        &self,
        addr: u32,
        data: &[u8],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        let halfwords = data.len() / 2;
        if halfwords == 0 || halfwords > 128 || !data.len().is_multiple_of(2) {
            return Err(FlashError::InvalidLength);
        }
        unsafe {
            write_volatile((self.faci_base + FACI_FSADDR_OFFSET) as *mut u32, addr);
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_PROGRAM);
            write_volatile(self.cmd_area as *mut u8, halfwords as u8);
            let mut i = 0;
            while i < data.len() {
                let mut db_rem = timeout_loops;
                while (self.status() & FSTATR_DBFULL) != 0 {
                    if db_rem == 0 {
                        return Err(FlashError::Timeout);
                    }
                    db_rem -= 1;
                    core::hint::spin_loop();
                }
                let hw = u16::from_le_bytes([data[i], data[i + 1]]);
                write_volatile(self.cmd_area as *mut u16, hw);
                i += 2;
            }
            write_volatile(self.cmd_area as *mut u8, FACI_CMD_CONFIRM);
            syncm();
            self.wait_ready(timeout_loops)
        }
    }

    /// Verify that `expected.len()` bytes starting at `addr` match `expected`.
    ///
    /// # Safety
    /// `addr..addr + expected.len()` must be readable flash memory.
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

    /// Switch the active RH850/U2x Dual-Map Code Flash bank (`BankA` / `BankB`)
    /// by writing the updated Option Byte words (`OPBT0..OPBT7`) via the FACI
    /// Configuration Set (`0x40`) command sequence.
    ///
    /// Returns the updated `[u32; 8]` Option Byte words that take effect on the
    /// next reset.
    ///
    /// # Safety
    /// - Caller must hold supervisor privilege and mask Code Flash ISRs.
    /// - The inactive target bank must already contain a valid bootable image
    ///   before triggering a reset.
    /// - `current_opbt` must reflect the device's active Option Bytes (with OCD
    ///   and clock bits intact) so unrelated configuration bits are preserved.
    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    pub unsafe fn switch_dual_map_bank(
        &self,
        target_bank: DualMapBank,
        current_opbt: &[u32; 8],
        timeout_loops: u32,
    ) -> Result<[u32; 8], FlashError> {
        let updated = encode_dual_map_opbt(current_opbt, target_bank);
        unsafe {
            self.set_pe_mode(PeMode::CodeFlashPe, timeout_loops)?;
            let res = self.issue_config_set_opbt(RH850_OPBT_BASE, &updated, timeout_loops);
            let exit = self.set_pe_mode(PeMode::Read, timeout_loops);
            res.and(exit)?;
        }
        Ok(updated)
    }

    #[cfg_attr(not(test), unsafe(link_section = ".ram_code.flash"))]
    #[inline(never)]
    unsafe fn issue_config_set_opbt(
        &self,
        opbt_addr: u32,
        words: &[u32; 8],
        timeout_loops: u32,
    ) -> Result<(), FlashError> {
        // Program two 16-byte (8 halfword) Configuration Set blocks covering OPBT0..3 and OPBT4..7.
        let mut block = 0;
        while block < 2 {
            let block_addr = opbt_addr.wrapping_add((block as u32) * 16);
            unsafe {
                write_volatile(
                    (self.faci_base + FACI_FSADDR_OFFSET) as *mut u32,
                    block_addr,
                );
                write_volatile(self.cmd_area as *mut u8, FACI_CMD_CONFIG_SET);
                write_volatile(self.cmd_area as *mut u8, 0x08);
                let mut w = 0;
                while w < 4 {
                    let word = words[block * 4 + w];
                    write_volatile(self.cmd_area as *mut u16, (word & 0xFFFF) as u16);
                    write_volatile(self.cmd_area as *mut u16, (word >> 16) as u16);
                    w += 1;
                }
                write_volatile(self.cmd_area as *mut u8, FACI_CMD_CONFIRM);
                syncm();
                self.wait_ready(timeout_loops)?;
            }
            block += 1;
        }
        Ok(())
    }
}
