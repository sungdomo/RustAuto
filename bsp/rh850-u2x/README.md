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
| `.stack` | Core PE stack (`r3`/`sp`) | `.stack` (Self-mapped Local RAM `0xFDE00000`, 64 KB) |

## RH850/U2B Startup & Hardware Notes
- **Memory map (`RH850/U2B HW UM` Table 4.1)**: `CFLASH` at `0x00000000` (6 MB default; 10 MB U2B10 / 24 MB U2B24), self-mapped `LOCAL_RAM` at `0xFDE00000` (64 KB), `CLUSTER_RAM` at `0xFE000000` (Cluster 0; 384 KB U2B6 / 512 KB+ U2B10/U2B24).
- **Lockstep & ECC (`U2B HW UM` §3.10.11 Table 3.259)**: `start.s` initializes `r1`–`r31`, enables FPU (`PSW.CU0`), clears basic + FPU system registers, zeroes `LOCAL_RAM` before setting `sp`, and invokes weak `_rustauto_watchdog_init`, `_rustauto_clock_init`, and `_rustauto_release_secondary_cores` bring-up hooks (wired automatically when enabling opt-in `rustauto-rh850` `bringup-*` Cargo features).
- **Asymmetric FXU (`U2B HW UM` Table 3.1)**: Only PE0 and PE2 (when enabled) implement FXU; `rh850-g4mh-unknown-none-eabi` keeps `+simd` opt-in so shared code runs safely on PE1/PE3–PE5.
- **LL/SC atomics (`U2B HW UM` §3.10.13)**: `ldl.*`/`stc.*`/`caxi` are valid only in Local RAM and Cluster RAM.

## Debugger Verification Checklist (CS+ / e² studio / E2 Emulator / TRACE32)
1. Confirm `r4` (`gp`), `r5` (`tp`), and `r30` (`ep`) initialization matches the CC-RH startup (`cstart.asm`), and `PSW.CU0` is set before FPU execution.
2. Confirm DWARF registers `0..31` map cleanly to `r0..r31` in CS+ / e² studio watch and stack windows.
3. Verify `prepare`/`dispose` frame unwinding (using emitted `.cfi_def_cfa_offset`/`.cfi_offset` DWARF CFI) and `EIINT`/`FEINT` interrupt return (`eiret`/`feret`).
4. Run the RAM-only C++17 HIL target (`make build-u2b24e-hil-c` → `build/clang-hil/u2b24e_hil_c.elf`, strictly inside `CLUSTER_RAM`/`LOCAL_RAM`) to validate G4MH DFPU, RTTI, `.eh_frame` C++17 exception unwinding, `setjmp`/`longjmp`, spinlock heap, per-core `errno`, and `gp`-relative `.sdata` on silicon once a debug probe is attached.
5. Starter debugger configurations shipped in this directory: `debug.cmm` (Lauterbach TRACE32 RAM-only load), `.gdbinit` (`gdb-multiarch` for E2/J-Link GDB server), and `launch.json` (VS Code). Automated GDB HIL runs via `python3 scripts/hil-u2b24e.py --elf <elf> --backend gdb --gdb-target localhost:2331`.
