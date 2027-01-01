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
