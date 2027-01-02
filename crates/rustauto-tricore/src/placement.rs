//! Declarative `macro_rules!` memory-placement macros for Infineon AURIX TriCore
//! (`DSPR0..5`, `PSPR0..5`, `DLMU0..5`, shared DLMU, and `.cal_overlay`).
//!
//! Each macro attaches `#[unsafe(link_section = "...")]` to the wrapped static
//! or function item(s) using the exact output section names mapped by
//! `bsp/tricore-tc3xx/memory.x`, `bsp/tricore-tc4xx/memory.x`,
//! `bsp/tricore-tc3xx/aurix-tc3xx-illd.ld`, and
//! `bsp/tricore-tc4xx/aurix-tc4dx-illd.ld`.

/// Place one or more initialized `static` items into a core-local Data
/// Scratchpad RAM (`DSPR0..DSPR5`) `.data_tcN` section with Flash LMA.
///
/// CPU0 copies `.data_tc0..5` from Flash into `DSPR0..5` via `__copy_table`
/// before releasing secondary cores.
///
/// # Example
/// ```ignore
/// rustauto_tricore::dspr_data!(tc1,
///     static mut CPU1_GAIN: u32 = 100;
/// );
/// ```
#[macro_export]
macro_rules! dspr_data {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".data_tc5")] $item)+ };
}

/// Place one or more zero-initialized `static` items into a core-local Data
/// Scratchpad RAM (`DSPR0..DSPR5`) `.bss_tcN` section.
///
/// CPU0 zeroes `.bss_tc0..5` via `__clear_table` before releasing secondary
/// cores.
///
/// # Example
/// ```ignore
/// rustauto_tricore::dspr_bss!(tc1,
///     static CPU1_TICKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// );
/// ```
#[macro_export]
macro_rules! dspr_bss {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".bss_tc5")] $item)+ };
}

/// Place one or more uninitialized `static` items into a core-local Data
/// Scratchpad RAM (`DSPR0..DSPR5`) `.noinit_tcN` section.
///
/// `.noinit_tc0..5` sections are excluded from `__clear_table` so contents
/// survive warm resets (subject to SRAM ECC validity).
#[macro_export]
macro_rules! dspr_noinit {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".noinit_tc5")] $item)+ };
}

/// Place one or more functions into a core-local Program Scratchpad RAM
/// (`PSPR0..PSPR5`) `.pspr_code_tcN` section with Flash LMA for zero-wait-state
/// execution.
///
/// Omitting the core selector defaults to `PSPR0` (`.pspr`). CPU0 copies
/// `.pspr_code` and `.pspr_code_tc1..5` from Flash into `PSPR0..5` via
/// `__copy_table` before releasing secondary cores.
///
/// # Example
/// ```ignore
/// rustauto_tricore::pspr_code!(tc1,
///     pub extern "C" fn fast_control_step(x: u32) -> u32 { x.wrapping_mul(3) }
/// );
/// ```
#[macro_export]
macro_rules! pspr_code {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".pspr_code_tc5")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".pspr")] $item)+ };
}

/// Place one or more initialized `static` items into Distributed LMU RAM
/// (`DLMU0..DLMU5`, mapped to non-cached Segment B `0xB000_xxxx`)
/// `.dlmu_data_tcN` with Flash LMA.
///
/// Omitting the core selector defaults to `DLMU0` (`.dlmu_data_tc0`).
#[macro_export]
macro_rules! dlmu_data {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc5")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".dlmu_data_tc0")] $item)+ };
}

/// Place one or more zero-initialized `static` items into Distributed LMU RAM
/// (`DLMU0..DLMU5`, mapped to non-cached Segment B `0xB000_xxxx`)
/// `.dlmu_bss_tcN`.
///
/// Omitting the core selector defaults to `DLMU0` (`.dlmu_bss_tc0`). Because
/// `DLMU0..DLMU5` reside in non-cached Segment B (`0xB000_xxxx`), this is safe
/// for shared [`crate::smp::SyncBarrier`] and cross-core atomic state even when
/// data caching (`DCON0`) is enabled.
#[macro_export]
macro_rules! dlmu_bss {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc5")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".dlmu_bss_tc0")] $item)+ };
}

/// Place one or more uninitialized `static` items into Distributed LMU RAM
/// (`DLMU0..DLMU5`, mapped to non-cached Segment B `0xB000_xxxx`)
/// `.dlmu_noinit_tcN` (excluded from `__clear_table`).
///
/// Omitting the core selector defaults to `DLMU0` (`.dlmu_noinit_tc0`).
#[macro_export]
macro_rules! dlmu_noinit {
    (tc0, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc0")] $item)+ };
    (tc1, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc1")] $item)+ };
    (tc2, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc2")] $item)+ };
    (tc3, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc3")] $item)+ };
    (tc4, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc4")] $item)+ };
    (tc5, $($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc5")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".dlmu_noinit_tc0")] $item)+ };
}

/// Place one or more initialized `static` items into shared `.shared_data`
/// (`DLMU0` in non-cached Segment B `0xB000_xxxx` VMA with Flash LMA, copied
/// by CPU0 via `__copy_table`).
#[macro_export]
macro_rules! shared_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_data")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into shared `.shared_bss`
/// (`DLMU0` in non-cached Segment B `0xB000_xxxx`, zeroed by CPU0 via
/// `__clear_table`).
#[macro_export]
macro_rules! shared_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_bss")]
            $item
        )+
    };
}

/// Place one or more uninitialized `static` items into shared `.shared_noinit`
/// (`DLMU0` in non-cached Segment B `0xB000_xxxx`, excluded from
/// `__clear_table`).
#[macro_export]
macro_rules! shared_noinit {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_noinit")]
            $item
        )+
    };
}

/// Place one or more calibration `static` items into `.cal_overlay`
/// (`DLMU0` in non-cached Segment B `0xB000_xxxx` RAM VMA with Flash LMA,
/// copied by CPU0 via `__copy_table` for runtime calibration tuning / overlay
/// RAM).
#[macro_export]
macro_rules! cal_overlay {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".cal_overlay")]
            $item
        )+
    };
}

/// Place one or more initialized `static` items into the `A0`-relative Small
/// Data Area (`.sdata`, VMA in `DSPR0` with Flash LMA copied via `__copy_table`).
#[macro_export]
macro_rules! sda_a0_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into the `A0`-relative
/// Small Data Area BSS (`.sbss` in `DSPR0`, zeroed via `__clear_table`).
#[macro_export]
macro_rules! sda_a0_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sbss")]
            $item
        )+
    };
}

/// Place one or more read-only `static` items into the `A1`-relative Small
/// Constant Area (`.sdata2` in `PFLASH`).
#[macro_export]
macro_rules! sda_a1_rodata {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata2")]
            $item
        )+
    };
}

/// Place one or more initialized `static` items into the `A8`-relative Small
/// Data Area (`.sdata3`, VMA in `DSPR0` with Flash LMA copied via `__copy_table`).
#[macro_export]
macro_rules! sda_a8_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata3")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into the `A8`-relative
/// Small Data Area BSS (`.sbss3` in `DSPR0`, zeroed via `__clear_table`).
#[macro_export]
macro_rules! sda_a8_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sbss3")]
            $item
        )+
    };
}

/// Place one or more initialized `static` items into the `A9`-relative Small
/// Data Area (`.sdata4`, VMA in `DSPR0` with Flash LMA copied via `__copy_table`).
#[macro_export]
macro_rules! sda_a9_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata4")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into the `A9`-relative
/// Small Data Area BSS (`.sbss4` in `DSPR0`, zeroed via `__clear_table`).
#[macro_export]
macro_rules! sda_a9_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sbss4")]
            $item
        )+
    };
}

/// Place one or more AUTOSAR functions into `.text.autosar_code` or an
/// 8-byte MPU-aligned safety partition section (`.autosar_code_qm`,
/// `.autosar_code_asil_a`..`.autosar_code_asil_d`).
///
/// Matches the ELF section names emitted by `runtime/c/include/autosar/MemMap.h`.
#[macro_export]
macro_rules! autosar_code {
    (qm, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_code_qm")] $item)+ };
    (asil_a, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_code_asil_a")] $item)+ };
    (asil_b, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_code_asil_b")] $item)+ };
    (asil_c, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_code_asil_c")] $item)+ };
    (asil_d, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_code_asil_d")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".text.autosar_code")] $item)+ };
}

/// Place one or more hot AUTOSAR functions into `.text_fast.autosar_code_fast`
/// (mapped into `PSPR0` with Flash LMA on TriCore, matching `START_SEC_CODE_FAST`).
#[macro_export]
macro_rules! autosar_code_fast {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".text_fast.autosar_code_fast")]
            $item
        )+
    };
}

/// Place one or more AUTOSAR read-only `static` items into
/// `.rodata.autosar_const` or an 8-byte MPU-aligned safety partition section
/// (`.autosar_const_qm`, `.autosar_const_asil_a`..`.autosar_const_asil_d`).
#[macro_export]
macro_rules! autosar_const {
    (qm, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_const_qm")] $item)+ };
    (asil_a, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_const_asil_a")] $item)+ };
    (asil_b, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_const_asil_b")] $item)+ };
    (asil_c, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_const_asil_c")] $item)+ };
    (asil_d, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_const_asil_d")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".rodata.autosar_const")] $item)+ };
}

/// Place one or more fast AUTOSAR read-only `static` items into
/// `.srodata.autosar_const_fast` (mapped into `A1`-relative `.sdata2` on
/// TriCore, matching `START_SEC_CONST_FAST`).
#[macro_export]
macro_rules! autosar_const_fast {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".srodata.autosar_const_fast")]
            $item
        )+
    };
}

/// Place one or more AUTOSAR calibration `static` items into `.cal_overlay`
/// (matching `START_SEC_CALIB_*` in `MemMap.h`).
#[macro_export]
macro_rules! autosar_calib {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".cal_overlay")]
            $item
        )+
    };
}

/// Place one or more AUTOSAR initialized `static` items into
/// `.data.autosar_data` or an 8-byte MPU-aligned safety partition section
/// (`.autosar_data_qm`, `.autosar_data_asil_a`..`.autosar_data_asil_d`).
#[macro_export]
macro_rules! autosar_var_init {
    (qm, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_data_qm")] $item)+ };
    (asil_a, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_data_asil_a")] $item)+ };
    (asil_b, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_data_asil_b")] $item)+ };
    (asil_c, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_data_asil_c")] $item)+ };
    (asil_d, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_data_asil_d")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".data.autosar_data")] $item)+ };
}

/// Place one or more AUTOSAR zero-initialized `static` items into
/// `.bss.autosar_bss` or an 8-byte MPU-aligned safety partition section
/// (`.autosar_bss_qm`, `.autosar_bss_asil_a`..`.autosar_bss_asil_d`).
#[macro_export]
macro_rules! autosar_var_cleared {
    (qm, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_bss_qm")] $item)+ };
    (asil_a, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_bss_asil_a")] $item)+ };
    (asil_b, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_bss_asil_b")] $item)+ };
    (asil_c, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_bss_asil_c")] $item)+ };
    (asil_d, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_bss_asil_d")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".bss.autosar_bss")] $item)+ };
}

/// Place one or more AUTOSAR non-initialized `static` items into
/// `.noinit.autosar_noinit` or an 8-byte MPU-aligned safety partition section
/// (`.autosar_noinit_qm`, `.autosar_noinit_asil_a`..`.autosar_noinit_asil_d`).
#[macro_export]
macro_rules! autosar_var_no_init {
    (qm, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_noinit_qm")] $item)+ };
    (asil_a, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_noinit_asil_a")] $item)+ };
    (asil_b, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_noinit_asil_b")] $item)+ };
    (asil_c, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_noinit_asil_c")] $item)+ };
    (asil_d, $($item:item)+) => { $(#[unsafe(link_section = ".autosar_noinit_asil_d")] $item)+ };
    ($($item:item)+) => { $(#[unsafe(link_section = ".noinit.autosar_noinit")] $item)+ };
}

/// Place one or more fast AUTOSAR initialized `static` items into
/// `.sdata.autosar_var_fast` (`A0`-relative `.sdata`, matching
/// `START_SEC_VAR_FAST_INIT_*`).
#[macro_export]
macro_rules! autosar_var_fast_init {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata.autosar_var_fast")]
            $item
        )+
    };
}

/// Place one or more fast AUTOSAR zero-initialized `static` items into
/// `.sbss.autosar_var_fast` (`A0`-relative `.sbss`, matching
/// `START_SEC_VAR_FAST_CLEARED_*`).
#[macro_export]
macro_rules! autosar_var_fast_cleared {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sbss.autosar_var_fast")]
            $item
        )+
    };
}

/// Place one or more fast AUTOSAR non-initialized `static` items into
/// `.noinit.autosar_var_fast` (matching `START_SEC_VAR_FAST_NO_INIT_*`).
#[macro_export]
macro_rules! autosar_var_fast_no_init {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".noinit.autosar_var_fast")]
            $item
        )+
    };
}
