//! Declarative `macro_rules!` memory-placement macros for Renesas RH850/U2x
//! (`PE0_LRAM..PE3_LRAM`, `CLUSTER_RAM`, and `CLUSTER1_RAM`).
//!
//! Each macro attaches `#[unsafe(link_section = "...")]` to the wrapped static
//! item(s) using the exact output section names mapped by
//! `bsp/rh850-u2x/memory.x`.

/// Place one or more initialized `static` items into a global per-PE Local RAM
/// view (`PE0_LRAM..PE3_LRAM`) `.data_peN` section with `CFLASH` LMA.
///
/// PE0 initializes only `PE0_LRAM` (`.data_pe0` / `.bss_pe0`) and
/// `CLUSTER1_RAM` via `rh850_init_multicore_ram` before releasing secondary PEs.
/// PE1 through PE3 each run `rh850_zero_local_ram_ecc` and `rh850_init_pe_ram`
/// after release to initialize their own `.data_pe1..3` sections; any shared
/// state prepared by PE0 before release belongs in `CLUSTER_RAM` or
/// `CLUSTER1_RAM`.
///
/// # Example
/// ```ignore
/// rustauto_rh850::pe_lram_data!(pe1,
///     static mut PE1_CONFIG: u32 = 0x1234;
/// );
/// ```
#[macro_export]
macro_rules! pe_lram_data {
    (pe0, $($item:item)+) => { $(#[unsafe(link_section = ".data_pe0")] $item)+ };
    (pe1, $($item:item)+) => { $(#[unsafe(link_section = ".data_pe1")] $item)+ };
    (pe2, $($item:item)+) => { $(#[unsafe(link_section = ".data_pe2")] $item)+ };
    (pe3, $($item:item)+) => { $(#[unsafe(link_section = ".data_pe3")] $item)+ };
}

/// Place one or more zero-initialized `static` items into a global per-PE Local
/// RAM view (`PE0_LRAM..PE3_LRAM`) `.bss_peN` section.
///
/// PE0 initializes only `PE0_LRAM` (`.data_pe0` / `.bss_pe0`) and
/// `CLUSTER1_RAM` via `rh850_init_multicore_ram` before releasing secondary PEs.
/// PE1 through PE3 each run `rh850_zero_local_ram_ecc` and `rh850_init_pe_ram`
/// after release to zero their own `.bss_pe1..3` sections; any shared state
/// prepared by PE0 before release belongs in `CLUSTER_RAM` or `CLUSTER1_RAM`.
///
/// # Example
/// ```ignore
/// rustauto_rh850::pe_lram_bss!(pe2,
///     static PE2_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// );
/// ```
#[macro_export]
macro_rules! pe_lram_bss {
    (pe0, $($item:item)+) => { $(#[unsafe(link_section = ".bss_pe0")] $item)+ };
    (pe1, $($item:item)+) => { $(#[unsafe(link_section = ".bss_pe1")] $item)+ };
    (pe2, $($item:item)+) => { $(#[unsafe(link_section = ".bss_pe2")] $item)+ };
    (pe3, $($item:item)+) => { $(#[unsafe(link_section = ".bss_pe3")] $item)+ };
}

/// Place one or more initialized `static` items into primary shared Cluster
/// RAM (`CLUSTER_RAM`) `.shared_data` with `CFLASH` LMA.
#[macro_export]
macro_rules! shared_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_data")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into primary shared
/// Cluster RAM (`CLUSTER_RAM`) `.shared_bss`.
///
/// Suitable for shared [`crate::smp::SyncBarrier`] and cross-PE atomic state.
#[macro_export]
macro_rules! shared_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_bss")]
            $item
        )+
    };
}

/// Place one or more uninitialized `static` items into primary shared Cluster
/// RAM (`CLUSTER_RAM`) `.shared_noinit`.
#[macro_export]
macro_rules! shared_noinit {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".shared_noinit")]
            $item
        )+
    };
}

/// Place one or more initialized `static` items into secondary shared Cluster
/// RAM (`CLUSTER1_RAM`) `.cluster1_data` with `CFLASH` LMA.
///
/// PE0 zeroes `CLUSTER1_RAM` for ECC safety and copies `.cluster1_data` from
/// `CFLASH` before releasing secondary PEs.
#[macro_export]
macro_rules! cluster1_data {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".cluster1_data")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into secondary shared
/// Cluster RAM (`CLUSTER1_RAM`) `.cluster1_bss`.
#[macro_export]
macro_rules! cluster1_bss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".cluster1_bss")]
            $item
        )+
    };
}

/// Place one or more uninitialized `static` items into secondary shared Cluster
/// RAM (`CLUSTER1_RAM`) `.cluster1_noinit`.
#[macro_export]
macro_rules! cluster1_noinit {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".cluster1_noinit")]
            $item
        )+
    };
}

/// Place one or more initialized `static` items into the `gp` (`r4`)-relative
/// Small Data Area (`.sdata`, VMA in `LOCAL_RAM` with `CFLASH` LMA).
#[macro_export]
macro_rules! gp_sdata {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sdata")]
            $item
        )+
    };
}

/// Place one or more zero-initialized `static` items into the `gp`
/// (`r4`)-relative Small Data Area BSS (`.sbss` in `LOCAL_RAM`).
#[macro_export]
macro_rules! gp_sbss {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".sbss")]
            $item
        )+
    };
}

/// Place one or more zero-initialized or runtime-initialized `static` items
/// into the `ep` (`r30`)-relative short-offset tiny data section (`.tdata` in
/// `LOCAL_RAM`).
///
/// `.tdata` is a `(NOLOAD)` section in `bsp/rh850-u2x/memory.x` that is
/// zero-initialized during `rh850_zero_local_ram_ecc` and is **not** copied
/// from `CFLASH`. Do not rely on non-zero static initializers in `.tdata`; use
/// [`gp_sdata!`] or [`autosar_var_fast_init!`] for initialized small data.
#[macro_export]
macro_rules! ep_tdata {
    ($($item:item)+) => {
        $(
            #[unsafe(link_section = ".tdata")]
            $item
        )+
    };
}

/// Place one or more AUTOSAR functions into `.text.autosar_code` or a
/// 4-byte MPU-aligned safety partition section (`.autosar_code_qm`,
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
/// (matching `START_SEC_CODE_FAST` in `MemMap.h`).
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
/// `.rodata.autosar_const` or a 4-byte MPU-aligned safety partition section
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
/// `.srodata.autosar_const_fast` (matching `START_SEC_CONST_FAST` in `MemMap.h`).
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
/// `.data.autosar_data` or a 4-byte MPU-aligned safety partition section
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
/// `.bss.autosar_bss` or a 4-byte MPU-aligned safety partition section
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
/// `.noinit.autosar_noinit` or a 4-byte MPU-aligned safety partition section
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
/// `.sdata.autosar_var_fast` (`gp`-relative `.sdata`, matching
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
/// `.sbss.autosar_var_fast` (`gp`-relative `.sbss`, matching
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
