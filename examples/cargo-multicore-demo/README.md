# RustAuto Multi-Core (`#![no_std]`) Demo

Demonstrates secondary-core release and bounded `SyncBarrier` boot rendezvous
across both automotive families using the sysroot HAL crates (`rustauto-tricore`
and `rustauto-rh850`) with zero external crate dependencies:

- **AURIX TriCore (`CPU0..CPU5`)**: Places `BOOT_BARRIER` in `.dlmu_bss_tc0`
  (`DLMU0`) via `rustauto_tricore::dlmu_bss!`, releases `CPU1..CPU5` via
  `rustauto_tricore::smp::{tc3xx,tc4xx}::release_secondary_cores`, and
  synchronizes all six cores (`rust_main` and `rust_main_core1..5`) with
  `SyncBarrier::wait_with_timeout` (`dsync` ordering).
- **Renesas RH850/U2x (`PE0..PE3`)**: Places `BOOT_BARRIER` in `.shared_bss`
  (`CLUSTER_RAM` per `bsp/rh850-u2x/memory.x`) via `rustauto_rh850::shared_bss!`,
  releases `PE1..PE3` via `BOOTCTRL` (`release_secondary_pes`), and
  synchronizes all four PEs (`rust_main` and `rust_main_pe1..3`) with
  `SyncBarrier::wait_with_timeout` (`syncm` + `snooze`).

## Building

```bash
# AURIX TriCore TC3xx (TC1.6.2)
cargo build --offline --release --target tricore-tc162-unknown-none-eabi

# AURIX TriCore TC4xx (TC1.8)
cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# Renesas RH850/U2x (G4MH)
cargo build --offline --release --target rh850-g4mh-unknown-none-eabi
```

To scaffold a standalone multi-core project with `bringup-flash-smp` enabled in
`Cargo.toml`, run:

```bash
cargo rustauto-new my-ecu --template multicore --target tricore-tc162-unknown-none-eabi
cargo rustauto-new my-rh850 --template multicore --target rh850-g4mh-unknown-none-eabi
```
