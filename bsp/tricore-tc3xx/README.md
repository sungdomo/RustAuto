# TriCore AURIX TC3xx BSP & Vendor Linker Interop

## LLD vs. Infineon ADS / TASKING `.lsl` Mapping

When linking Rust static libraries (`lib*.a`) inside an **Infineon AURIX Development Studio (ADS)** or **TASKING** project, map RustAuto sections to TASKING `.lsl` groups as follows:

| RustAuto ELF Section | Purpose | TASKING `.lsl` Group / Memory |
| :--- | :--- | :--- |
| `.text`, `.text.*` | Executable code (`PFLASH0` cached `0x80000000` / non-cached `0xA0000000`) | `pflash0` (`code`) |
| `.rodata`, `.rodata.*` | Constants & calibration read-only data | `pflash0` (`rodata`) |
| `.data`, `.data.*` | Initialized globals (LMA in Flash, VMA in `DSPR0`) | `dspr0` (`data`, copy table) |
| `.bss`, `.bss.*` | Zero-initialized globals | `dspr0` (`bss`) |
| `.csa` | 64-byte aligned Hardware Context Save Area pool | `csa_tc0` (`align = 64`) |
| `.inttab*`, `.traptab*` | Interrupt & trap vector tables | `inttab_tc0`, `traptab_tc0` |

## Debugger Verification Checklist (ADS / UDE / TRACE32)
1. Confirm `BMHD` (Boot Mode Header) placement if flashing physical AURIX silicon.
2. Verify `FCX` / `LCX` CSA initialization matches `__CSA_BEGIN`..`__CSA_END`.
3. Verify DWARF register mapping (`0..15`=`d0..d15`, `16..31`=`a0..a15`) and call-stack unwinding across hardware CSA links.
