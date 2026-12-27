# AURIX TC4xx (TriCore TC1.8) BSP & Board Design

Linker scripts (`memory.x`, `ram-hil.x`, `ram-hil-std.x`) and startup stubs (`start.s`, `start_ram.s`) calibrated against the **Infineon AURIX TC4Dx User Manual v1.1** and **TriCore TC1.8 Architecture Manual V1.0.0**.

## 1. Full Device Memory Map (`memory.x`)

| Region | Origin | Size | Notes |
| --- | --- | --- | --- |
| `PFLASH00` | `0x8000_0000` | 2 MiB | Cached NVM program flash (`0xA000_0000` uncached); `.text`, `.rodata`, `.sdata2` (`A1`), `.clear_sec` (`__clear_table`), `.copy_sec` (`__copy_table`) |
| `DSPR0` | `0x7000_0000` | 240 KiB | Core 0 Data Scratch-Pad RAM (+16 KiB ext/DCACHE at `0x7003_C000`); paired `.sdata`/`.sbss` (`A0`), `.sdata3`/`.sbss3` (`A8`), `.sdata4`/`.sbss4` (`A9`), `.data`, `.bss`, `.csa`, `.stack` |
| `PSPR0` | `0x7010_0000` | 64 KiB | Core 0 Program Scratch-Pad RAM (+32 KiB ext/PCACHE at `0x7011_0000`); `.pspr_code` copied from `PFLASH00` via `__copy_table` |

## 2. Small Data Area (SDA) Base Register Map & Flash Startup Contract

Both `start.s` (flash) and `start_ram.s` (RAM HIL) mask interrupts (`disable`), initialize the stack pointer (`A10`), all four TriCore EABI Small Data Area base registers (`A0`/`A1`/`A8`/`A9`), and the 64-byte CSA free list (`PCXI`/`FCX`/`LCX` from `__CSA_BEGIN`..`__CSA_END`) before entering `rust_main` / `__rustauto_crt_start`. In flash builds (`memory.x` + `start.s`), `_start` walks linker-generated `__copy_table` (`.pspr_code`, `.data`, `.sdata`, `.sdata3`, `.sdata4`) and `__clear_table` (`.bss`, `.sbss`, `.sbss3`, `.sbss4`) and executes `isync` before calling `rust_main`:

| Register | Linker Symbol | ELF Relocation | Matched Sections | Placement (`memory.x` / `ram-hil.x`) |
| :---: | :--- | :--- | :--- | :--- |
| `A0` | `_SMALL_DATA_` | `R_TRICORE_16SM` | `.sdata`, `.sbss` (and `.*`) | `DSPR0` |
| `A1` | `_SMALL_DATA2_` | `R_TRICORE_16SB` | `.sdata2`, `.sbss2`, `.srodata`, `.zrodata` | `PSPR0` (`PFLASH00` in Flash builds) |
| `A8` | `_SMALL_DATA3_` | `R_TRICORE_16S2` | `.sdata3`, `.sbss3`, `.a8data` | `DSPR0` |
| `A9` | `_SMALL_DATA4_` | `R_TRICORE_16S3` | `.sdata4`, `.sbss4`, `.a9data` | `DSPR0` |

## 3. RAM-Only HIL Memory Layout (`ram-hil.x` — Zero PFLASH Writes)

`ram-hil.x` and `start_ram.s` execute strictly from `PSPR0` (`0x7010_0000..0x7011_0000`, `64 KiB`) and upper `DSPR0` (`0x7003_0000..0x7003_8000`, `32 KiB`), leaving all existing PFLASH firmware intact:

- **`PSPR0` (`0x7010_0000`, 64K)**: `.text._start`, 256B-aligned `.text.trap_table` (`BTV`), 256B-aligned `.text.hv_trap_table` (`BHV`), `.text`, `.rodata`, `.sdata2` (`A1`), `.init_array`, `.fini_array`.
- **`DSPR0` (`0x7003_0000`, 32K)**: 64B-aligned `.mailbox` (`128 B`), `.sdata` (`A0`), `.sbss`, `.sdata3` (`A8`), `.sbss3`, `.sdata4` (`A9`), `.sbss4`, `.data`, `.bss`, `.heap` (`4 KiB`), `.csa` (`8 KiB`, strictly 64B-aligned), `.stack` (`4 KiB`).

## 4. Build & HIL Targets

```sh
# Offline Flash template build
llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj \
  bsp/tricore-tc4xx/start.s -o build/bsp/tricore_tc4xx_start.o
rustc --target tricore-tc18-unknown-none-eabi --edition 2024 -O \
  -C link-arg=-Tbsp/tricore-tc4xx/memory.x \
  -C link-arg=build/bsp/tricore_tc4xx_start.o \
  app.rs -o app.elf

# Host-verified RAM-only HIL ELFs (zero PFLASH PT_LOAD segments)
make build-tc4d9-hil       # Rust base (f32/f64 DFPU, div64, DSP, fib, CPU_ID/CORE_ID)
make build-tc4d9-hil-ext   # Rust extended (-O2/-Oz atomics, traps, IEEE-754, SDA, CoreMark)
make build-tc4d9-hil-hv    # Rust TC1.8 virtualization (+hv, mtdcr/mfdcr, rfh, hvcall)
make build-tc4d9-hil-c     # Standalone C++17 (tc18 multilib DFPU, RTTI, EH, setjmp, spinlocks, A0/A1 SDA)
make build-tc4d9-hil-smp   # Dual-core CPU0+CPU1 SMP (spinlocks, errno, heap, EH, rustauto-atomic64)
make build-tc4d9-hil-std       # Rust std + panic=unwind (ram-hil-std.x, PSPR0 .text + DSPR0 data/EH)
make build-tc4d9-hil-std-smp   # Dual-core CPU0+CPU1 Rust std SMP (Mutex, RwLock, OnceLock, TLS, heap, unwind)

# Live execution on connected AURIX TriBoard TC4X9 via iC7mini + winIDEA
make hil-tc4d9 hil-tc4d9-ext hil-tc4d9-hv hil-tc4d9-dwarf hil-tc4d9-c hil-tc4d9-smp hil-tc4d9-std hil-tc4d9-std-smp
```

## 5. Verified Live TC4D9XP Silicon Results (`CPU_ID = 0x00c0c031`, `iC7mini` + `winIDEA`)

| Suite | Status | Key Measured Details |
| :--- | :---: | :--- |
| Base HIL (`hil-tc4d9.py`) | **12/12 PASS** | `fnv1a`, `mul.u`, TC1.8 `div64`/`rem64`, `f32` (`1H`) & `f64` (`2H`) DFPU, DSP, `fib(10)=55`, live `CPU_ID`/`CORE_ID` |
| Extended HIL (`hil-tc4d9-ext.py`) | **PASS** | `u32`/`u16`/`u8` atomics (`67`/`40`/`57`), RAM `BTV` `syscall 3`, IEEE-754 edges & `ftohp`/`hptof`, `.sdata` `[a0]`, 24B `sret` |
| CoreMark-Style (`CCNT` `0xFC04`) | **PASS** | `-O2`: **`33,423 cycles`** / `8,870 B` · `-Oz`: **`143,549 cycles`** / `6,136 B` (**-30.8%** size), `CRC = 0xfa97c4c4` |
| Virtualization (`+hv`, `hil-tc4d9-hv.py`) | **15/15 PASS** | `VCON0`/`VCON1`/`VCON2`/`BHV`, 64-bit `mtdcr`/`mfdcr` L2 MPU, `VM0` → `rfh` → `VM1` → `hvcall 7`/`42` |
| DWARF & CSA Unwinding (`hil-tc4d9-dwarf.py`) | **PASS** | Symbols-only `winIDEA`, `fib` BP (`D4=[10,9,8,7]`), 5-deep `PCXI` CSA chain & 6-frame call stack |
| Standalone C++17 HIL (`hil-tc4d9-c.py`) | **8/8 PASS** | `core_id=0`, `A0`/`A1` SDA `0x12345678`, RTTI `0xcafe`, `.eh_frame` + CSA EH `0xe43b` (40× >32-CSA), `setjmp` `42`, DFPU `483`, `errno` `17` |
| Dual-Core `CPU0+CPU1` SMP HIL (`hil-tc4d9-smp.py`) | **12/12 PASS** | `swap.w`+`dsync` lock `4000`, per-core `errno` `101`/`202`, concurrent heap `64`/`64`, concurrent EH `210`/`2100`, `rustauto-atomic64` `0x2_0000_07b0` |
| Rust `std` & `panic=unwind` HIL (`hil-tc4d9-std.py`) | **10/10 PASS** | `core_id=0`, collections `1489`, 64B `alloc`, `Mutex`/`RwLock`/`OnceLock`/`TLS` `176`, `println!`, LIFO `Drop` `catch_unwind` `0x321`, `resume_unwind` `99`, 40× >32-CSA `20`, `f64` DFPU `63` (TC1.8 `PCXI.UL` bit-20 fix) |
| Dual-Core `CPU0+CPU1` Rust `std` SMP (`hil-tc4d9-std-smp.py`) | **12/12 PASS** | `core_id` `0`/`1`, `Mutex` `4000`, `RwLock` `2000`, `OnceLock` `0x777`, `thread_local!` `101`/`202`, `Box`/`Vec` heap `64`/`64`, `catch_unwind`+`Drop` `210`/`2100` (`DIV`/`DIV.U` `Inst{19-16}=1H` fix) |

Prerequisites for live HIL:
- Python venv at `build/venv-hil` with `isystem.connect` installed.
- `winIDEA` (Snap `latest/edge`, `9.21.389+`) configured with `Emulator=iC7mini` and `SubCPU/SFRName=TC4D9XP` (default workspace `~/Documents/RustAuto.xjrf`).
- Starter debugger configurations shipped in this directory: `debug.cmm` (Lauterbach TRACE32 RAM-only load), `.gdbinit` (`gdb-multiarch`), and `launch.json` (VS Code).

> **Note:** On Flash-booted TC4Dx silicon, `bsp/tricore-tc4xx/start.s` emits default 256-byte-aligned 8-class weak trap and hypervisor trap tables (`.traptab_tc0` and `.hvtab_tc0` via `bsp/common/tricore_traptab.inc`) and invokes weak `_rustauto_watchdog_init`, `_rustauto_clock_init`, and `_rustauto_release_secondary_cores` hooks. Pair `memory.x` with a valid Boot Mode Header (BMHD) in `.boot.bmhd`, and either enable opt-in `rustauto-tricore` bring-up features (`bringup-flash` / `bringup-flash-smp`) or call `rustauto_tricore::{endinit, watchdog, clock, smp}` directly before enabling interrupts or virtualization (`VCON0.VEN`).
