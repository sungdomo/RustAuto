# AURIX TC4xx (TriCore TC1.8) BSP Template

Linker script (`memory.x`) and minimal startup stub (`start.s`) calibrated
against the **Infineon AURIX TC4Dx User Manual v1.1** and **TriCore TC1.8
Architecture Manual V1.0.0**:

| Region | Origin | Size | Notes |
| --- | --- | --- | --- |
| `PFLASH00` | `0x8000_0000` | 2 MiB | Cached NVM program flash (`0xA000_0000` uncached) |
| `DSPR0` | `0x7000_0000` | 240 KiB | Core 0 Data Scratch-Pad RAM (+16 KiB ext/DCACHE at `0x7003_C000`) |
| `PSPR0` | `0x7010_0000` | 64 KiB | Core 0 Program Scratch-Pad RAM (+32 KiB ext/PCACHE at `0x7011_0000`) |

## Build & Link

```sh
llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj \
  bsp/tricore-tc4xx/start.s -o build/bsp/tricore_tc4xx_start.o
rustc --target tricore-tc18-unknown-none-eabi --edition 2024 -O \
  -C link-arg=-Tbsp/tricore-tc4xx/memory.x \
  -C link-arg=build/bsp/tricore_tc4xx_start.o \
  app.rs -o app.elf
```

> **Note:** On real TC4Dx silicon, pair this template with a valid Boot Mode
> Header (BMHD) in `.boot.bmhd`, disable/service the CPU & safety watchdogs,
> and configure `BIV`, `BTV`, and `BHV` (hypervisor vector table) before
> enabling interrupts or virtualization (`VCON0.VEN`).
