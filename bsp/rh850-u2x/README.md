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

### Automated `rlink` to LLD Translation (`scripts/rlink-to-ld.py`)

Convert an existing Renesas CC-RH `rlink` `.sub` command file or `-start` / `-rom` layout directly into an LLD-compatible `.ld` script following `bsp/rh850-u2x/memory.x` conventions:

```bash
python3 scripts/rlink-to-ld.py project.sub -o memory_generated.ld
python3 scripts/rlink-to-ld.py \
  -cpu=u2b6 -entry=_start \
  -start=RESET,EIINTTBL/00000000,.text,.const,.data/00004000,.data.R,.sdata.R,.bss,.sbss,.stack/FDE00000 \
  -rom=.data=.data.R,.sdata=.sdata.R \
  -o memory_generated.ld
```

Supported CC-RH directives: `-start`, `-rom`, `-entry`, `-cpu`, and `-output`. Unsupported directives fail fast with structured `file:line` diagnostics unless `--allow-unsupported` is passed.

## Scaffolding CS+ / e² studio Projects & ISS / E2 Runner Presets

Scaffold a new RH850 project with Renesas ISS runner wiring and starter CS+ and e² studio debug configurations:

```bash
cargo rustauto-new my-rh850-app \
  --target rh850-g4mh-unknown-none-eabi \
  --board iss \
  --debuggers csplus,e2studio
```

- **CS+ starter files**: `debug_csplus.mtpj` (project XML pre-populated with device ID `R7F702544` for G4MH / `R7F701587` for G3M, ELF download path, and `rust_main`/`main` + `_halt` breakpoints) and `debug_csplus.py` (CS+ Python debug script).
- **e² studio starter file**: `debug-e2studio.launch` (Renesas GDB Hardware Debugging launch configuration for ISS or E2).
- **Cargo runner wiring**: `--board iss` writes `runner = "rustauto-runner --backend renesas-iss --cpu <cpu>"` to `.cargo/config.toml` so `cargo run` launches Renesas ISS automatically when installed.
- **Built-in `rustauto-runner` presets**:
  - `--backend renesas-iss`: validates the RH850 ELF32 image and invokes the local Renesas CS+ / ISS executable (override path via `RUSTAUTO_RENESAS_ISS_BIN`).
  - `--backend e2-gdb`: validates the RH850 ELF32 image and connects to Renesas E2 GDB Server (`e2-server-gdb`, override via `RUSTAUTO_E2_SERVER_BIN` or connect to an existing server via `--gdb-target localhost:61234` / `RUSTAUTO_E2_GDB_TARGET`).

> **Note**: Proprietary Renesas binaries are not bundled with RustAuto. Live Renesas ISS execution (`KB-001`) and interactive CS+/e² studio DWARF unwinding (`KB-006`) qualification remain open in `qualification/KNOWN_BUGS.md` pending live vendor-tool runs across `-O0`, `-O2`, and `-Oz`.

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

## Probe-Free Daily HIL (`Y-RH850-U2B24E-TB-RAA271084` USB-C + Resident RAM-Loader)

On the `Y-RH850-U2B24E-TB-RAA271084` target board (`R20UT5696ED0100`), the onboard USB-C `CP2102N` bridge (`/dev/ttyUSB0`) connects exclusively to user UART **`RLIN33`** (`0xFF89_B300`, `P20_0` = `RLIN33TX`, `P20_3` = `RLIN33RX`, `20 MHz` main crystal) and is not wired to `FLMD0`/`FPDR`/`FPDT`. Moreover, `rfp-cli -d RH850/U2x` requires an **E2** (`-t e2`) or **E2 Lite** (`-t e2l`) programmer to emit the `FLMD0` pulse train (`R01UH1046EJ0150` §63.7.4).

To avoid needing a debug probe for daily HIL runs, flash the tiny resident RAM-loader (`bsp/rh850-u2x/ram-loader/`) into Code Flash (`0x0000_0000`, strictly excluding `OPBT`) **once**, then run all RAM-only HIL suites directly over USB-C `/dev/ttyUSB0`:

```bash
# 1. Build real-board (.elf/.mot) and QEMU (-M rh850-u2b) RAM-loader images
make build-u2b24e-ram-loader

# 2. Verify end-to-end serial RAM-loader protocol live on qemu-system-rh850
make test-u2b24e-ram-loader-qemu

# 3. One-time Code Flash programming via Renesas Flash Programmer CLI (never uses -erase-chip)
make flash-u2b24e-ram-loader RH850_RFP_TOOL=e2l

# 4. Run base/ext/hv/std HIL tests over onboard USB-C /dev/ttyUSB0 (no debug probe required)
make hil-u2b24e-serial RH850_SERIAL_PORT=/dev/ttyUSB0 RH850_SERIAL_BAUD=115200
```

> **Note:** Before flashing physical `Y-RH850-U2B24E-TB-RAA271084` silicon, confirm the exact `P20_0` (`RLIN33TX`) and `P20_3` (`RLIN33RX`) alternate-function indices in Renesas Appendix `E02-02_List of Port Functions.xlsx` and override via `RUSTAUTO_U2B24E_RLIN33_TX_ALT` / `RUSTAUTO_U2B24E_RLIN33_RX_ALT` at build time if they differ from `1`.
