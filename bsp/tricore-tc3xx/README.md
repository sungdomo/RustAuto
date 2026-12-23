# TriCore AURIX TC3xx BSP & Vendor Linker Interop

## LLD vs. Infineon ADS / TASKING `.lsl` Mapping

When linking Rust static libraries (`lib*.a`) or standalone C11/C++17 (`tc162` multilib) objects inside an **Infineon AURIX Development Studio (ADS)** or **TASKING** project, map RustAuto sections to TASKING `.lsl` groups as follows:

| RustAuto ELF Section | Purpose | SDA Base / Reloc | TASKING `.lsl` Group / Memory |
| :--- | :--- | :---: | :--- |
| `.text`, `.text.*` | Executable code (`PFLASH0` cached `0x80000000` / non-cached `0xA0000000`) | — | `pflash0` (`code`) |
| `.rodata`, `.rodata.*` | Constants & calibration read-only data | — | `pflash0` (`rodata`) |
| `.sdata2`, `.sbss2`, `.srodata`, `.zrodata` | Read-only small data literal area | `A1` (`R_TRICORE_16SB`) | `pflash0` (`_SMALL_DATA2_`) |
| `.data`, `.data.*` | Initialized globals (LMA in Flash, VMA in `DSPR0`) | — | `dspr0` (`data`, copy table) |
| `.sdata`, `.sbss` | Global small data area | `A0` (`R_TRICORE_16SM`) | `dspr0` (`_SMALL_DATA_`) |
| `.sdata3`, `.sbss3`, `.a8data` | System / RTOS small data area | `A8` (`R_TRICORE_16S2`) | `dspr0` (`_SMALL_DATA3_`) |
| `.sdata4`, `.sbss4`, `.a9data` | User / peripheral small data area | `A9` (`R_TRICORE_16S3`) | `dspr0` (`_SMALL_DATA4_`) |
| `.bss`, `.bss.*` | Zero-initialized globals | — | `dspr0` (`bss`) |
| `.csa` | 64-byte aligned Hardware Context Save Area pool | — | `csa_tc0` (`align = 64`) |
| `.inttab*`, `.traptab*` | Interrupt & trap vector tables | — | `inttab_tc0`, `traptab_tc0` |

## C11 / C++17 Multilib Usage

Select `--target=tricore-unknown-none-eabi -mcpu=tc37x` (also matches `tc27x` and `tc39x`), which resolves automatically via `lib/clang-runtimes/multilib.yaml` to `tricore/tc162/` (`e_flags = 0x100000`, single-precision FPU, soft `f64`, 64-CSA `crt0.o`, spinlock-protected `libc.a`/`libc++.a`).

## Debugger Verification Checklist (ADS / UDE / TRACE32 / winIDEA)
1. Confirm `BMHD` (Boot Mode Header) placement if flashing physical AURIX silicon.
2. Verify `FCX` / `LCX` CSA initialization matches `__CSA_BEGIN`..`__CSA_END` and `A0`/`A1`/`A8`/`A9` match `_SMALL_DATA*`.
3. Verify DWARF register mapping (`0..15`=`d0..d15`, `16..31`=`a0..a15`) and call-stack unwinding across hardware CSA links.
