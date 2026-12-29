# TriCore AURIX TC3xx BSP & Vendor Linker Interop

## LLD vs. Infineon ADS / TASKING `.lsl` Mapping

When linking Rust static libraries (`lib*.a`) or standalone C11/C++17 (`tc162` multilib) objects inside an **Infineon AURIX Development Studio (ADS)** or **TASKING** project, map RustAuto sections to TASKING `.lsl` groups as follows:

| RustAuto ELF Section | Purpose | SDA Base / Reloc | TASKING `.lsl` Group / Memory |
| :--- | :--- | :---: | :--- |
| `.text`, `.text.*` | Executable code (`PFLASH0` cached `0x80000000` / non-cached `0xA0000000`) | — | `pflash0` (`code`) |
| `.rodata`, `.rodata.*` | Constants & calibration read-only data | — | `pflash0` (`rodata`) |
| `.sdata2`, `.sbss2`, `.srodata`, `.zrodata` | Read-only small data literal area | `A1` (`R_TRICORE_16SB`) | `pflash0` (`_SMALL_DATA2_`) |
| `.data`, `.data.*` | Initialized globals (LMA in Flash, VMA in `DSPR0`) | — | `dspr0` (`data`, copy table) |
| `.pspr`, `.pspr.*` | Hot code copied from Flash to `PSPR0` (`.pspr_code`) | — | `pspr0` (`code`, copy table) |
| `.sdata`, `.sbss` | Global small data area (paired contiguously in `DSPR0`) | `A0` (`R_TRICORE_16SM`) | `dspr0` (`_SMALL_DATA_`) |
| `.sdata3`, `.sbss3`, `.a8data` | System / RTOS small data area (paired contiguously in `DSPR0`) | `A8` (`R_TRICORE_16S2`) | `dspr0` (`_SMALL_DATA3_`) |
| `.sdata4`, `.sbss4`, `.a9data` | User / peripheral small data area (paired contiguously in `DSPR0`) | `A9` (`R_TRICORE_16S3`) | `dspr0` (`_SMALL_DATA4_`) |
| `.bss`, `.bss.*` | Zero-initialized globals | — | `dspr0` (`bss`, clear table) |
| `.csa` | 64-byte aligned Hardware Context Save Area pool | — | `csa_tc0` (`align = 64`) |
| `.inttab*`, `.traptab*` | Interrupt & trap vector tables | — | `inttab_tc0`, `traptab_tc0` |

## Flash Startup Contract & Offline Build (`start.s` + `memory.x`)

For physical AURIX TC3xx silicon (`DSPR0` at `0x7000_0000`, `PSPR0` at `0x7010_0000`, `PFLASH0` at `0x8000_0000`), link with `bsp/tricore-tc3xx/start.s` and `bsp/tricore-tc3xx/memory.x`. On reset, `_start` executes `disable`, emits a default 256-byte-aligned 8-class weak trap vector table in `.traptab_tc0` (via `bsp/common/tricore_traptab.inc`), initializes `A10` (`__STACK_BEGIN`), `A0`/`A1`/`A8`/`A9` (`_SMALL_DATA*`), `ISP`, `BTV`/`BIV`, and 64-byte CSA frames dynamically from `__CSA_BEGIN`..`__CSA_END` (`PCXI`/`FCX`/`LCX`), invokes the weak bring-up hooks `_rustauto_watchdog_init` and `_rustauto_clock_init`, walks linker-generated `__copy_table` (`.pspr_code`, `.data`, `.sdata`, `.sdata3`, `.sdata4`) and `__clear_table` (`.bss`, `.sbss`, `.sbss3`, `.sbss4`), runs `.init_array`, invokes weak `_rustauto_release_secondary_cores`, and calls `rust_main`. Enable opt-in `rustauto-tricore` features (`bringup-flash`, `bringup-flash-smp`, or individual `bringup-*` features) to wire HAL implementations into those hooks automatically.

```sh
# Offline AURIX TC3xx flash build
llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj \
  bsp/tricore-tc3xx/start.s -o build/bsp/tricore_tc3xx_start.o
rustc --target tricore-tc162-unknown-none-eabi --edition 2024 -O \
  -C link-arg=-Tbsp/tricore-tc3xx/memory.x \
  -C link-arg=build/bsp/tricore_tc3xx_start.o \
  app.rs -o app.elf
```

> **Note:** `bsp/tricore-tc3xx/start_qemu.s` and `bsp/tricore-tc3xx/qemu-testboard.x` are strictly for QEMU `-M tricore_testboard` (`DSPR0` at `0xD000_0000`) and must not be used for physical AURIX silicon memory maps.

## C11 / C++17 Multilib Usage

Select `--target=tricore-unknown-none-eabi -mcpu=tc37x` (also matches `tc27x` and `tc39x`), which resolves automatically via `lib/clang-runtimes/multilib.yaml` to `tricore/tc162/` (`e_flags = 0x100000`, single-precision FPU, soft `f64`, 64-CSA `crt0.o`, spinlock-protected `libc.a`/`libc++.a`).

## Debugger Verification Checklist (ADS / UDE / TRACE32 / winIDEA)
1. Projects scaffolded with `cargo-rustauto-new --board silicon` automatically link `rustauto-bmhd` (`Tc3xxBmhd`) into `.bmhd_0` and `.bmhd_0_copy`. Run `rustauto-runner --flash` (with `--flasher gdb-load` or `--flasher external --flash-cmd ...`) to validate PFLASH ranges, BMHD CRC-32, and unlocked UCB confirmation before programming physical AURIX silicon.
2. Verify `FCX` / `LCX` CSA initialization matches `__CSA_BEGIN`..`__CSA_END` and `A0`/`A1`/`A8`/`A9` match `_SMALL_DATA*`.
3. Verify DWARF register mapping (`0..15`=`d0..d15`, `16..31`=`a0..a15`) and call-stack unwinding across hardware CSA links.
4. Starter debugger configurations shipped in this directory: `debug.cmm` (Lauterbach TRACE32; pass `flash` as the 3rd argument for `FLASH.ReProgram`), `.gdbinit` (`gdb-multiarch` for QEMU/probe), and `launch.json` (VS Code).
