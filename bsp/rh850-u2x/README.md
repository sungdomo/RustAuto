# Renesas RH850/U2x BSP & Vendor Linker Interop

## LLD vs. Renesas CC-RH `rlink` Mapping

When linking Rust static libraries (`lib*.a`) inside **Renesas CS+** or **e² studio** using `rlink`, map RustAuto ELF sections to CC-RH `-start` section layout options:

| RustAuto ELF Section | Purpose | CC-RH `rlink` Equivalent |
| :--- | :--- | :--- |
| `.vectortable`, `.eiint_table` | Reset & exception/EIINT vector table | `RESET`, `EIINTTBL` (Code Flash `0x00000000`) |
| `.text`, `.text.*` | Executable code | `.text` (`PFLASH` / Code Flash) |
| `.rodata`, `.rodata.*` | Constants & read-only tables | `.const` |
| `.data`, `.sdata` | Initialized globals (ROM-to-RAM copy via `_INITSCT`) | `.data`, `.sdata` (`-rom=.data=.data.R`) |
| `.bss`, `.sbss` | Zero-initialized globals | `.bss`, `.sbss` |
| `.stack` | Core PE stack (`r3`/`sp`) | `.stack` (Local RAM `0xFEDE0000`) |

## Debugger Verification Checklist (CS+ / e² studio / E2 Emulator / TRACE32)
1. Confirm `r4` (`gp`), `r5` (`tp`), and `r30` (`ep`) initialization matches the CC-RH startup (`cstart.asm`).
2. Confirm DWARF registers `0..31` map cleanly to `r0..r31` in CS+ / e² studio watch and stack windows.
3. Verify `prepare`/`dispose` frame unwinding and `EIINT` interrupt return (`eiret`).
