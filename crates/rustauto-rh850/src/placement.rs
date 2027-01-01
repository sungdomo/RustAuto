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
