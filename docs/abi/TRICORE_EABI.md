# TriCore EABI & Board-Vendor Interoperability Specification

Target cores: **Infineon AURIX TC1.6.2 (TC2xx/TC3xx)** and **TC1.8 (TC4xx)**.
Primary vendor toolchain targets: **Infineon AURIX Development Studio (ADS) / TASKING** and **HighTec / GCC TriCore EABI**.

## 1. Register Architecture

TriCore implements a **split register file** with 16 data registers and 16 address registers (32-bit each):

| Register Class | Registers | DWARF IDs | ABI Role |
| :--- | :--- | :--- | :--- |
| Data (`DataRegs`) | `d0`–`d3` | `0`–`3` | Caller-saved scratch; `d2` (and `e2`) return value |
| Data (`DataRegs`) | `d4`–`d7` | `4`–`7` | Scalar argument registers (caller-saved) |
| Data (`DataRegs`) | `d8`–`d15` | `8`–`15` | Upper-context callee-saved (saved automatically in CSA) |
| Extended Data (`ExtRegs`) | `e0, e2, e4, e6, e8, e10, e12, e14` | — | Even/odd 64-bit pairs (`e4` = `d4:d5`, `e6` = `d6:d7`, `e2` = `d2:d3`) |
| Address (`AddrRegs`) | `a0, a1` | `16, 17` | Global small-data base registers (system/EABI global) |
| Address (`AddrRegs`) | `a2`–`a3` | `18`–`19` | `a2` pointer return value; `a3` scratch |
| Address (`AddrRegs`) | `a4`–`a7` | `20`–`23` | Pointer argument registers (caller-saved) |
| Address (`AddrRegs`) | `a8, a9` | `24, 25` | System/RTOS small-data base registers (reserved by EABI) |
| Address (`AddrRegs`) | `a10` | `26` | Stack Pointer (`SP`), upper-context CSA |
| Address (`AddrRegs`) | `a11` | `27` | Return Address (`RA`), upper-context CSA |
| Address (`AddrRegs`) | `a12`–`a15` | `28`–`31` | Upper-context callee-saved (saved automatically in CSA) |
| Pair Address (`PairAddrRegs`) | `p0, p2, ..., p14` | — | Even/odd 64-bit address pairs |

## 2. Hardware Context Save Area (CSA)

Unlike ARM or RISC-V, TriCore `call` and `ret` instructions **automatically** save and restore the **Upper Context** (`pcxi`, `psw`, `a10`–`a11`, `d8`–`d15`, `a12`–`a15`) in a hardware-managed linked list of 64-byte CSA blocks in DSPR RAM:

- **Lower Context** (`a2`–`a7`, `d0`–`d7`, `pcxi`, `a11`) is saved explicitly with `svlcx` and restored with `rslcx` when needed (e.g., interrupt handlers before `rfe`).
- **Compiler Implications**:
  - Function prologues do **not** push `d8`–`d15` or `a12`–`a15` onto the data stack (`a10`), because the hardware `call` already saved them into a CSA block.
  - Stack-depth analysis (`-Z emit-stack-sizes`) must track **both** data stack bytes and worst-case CSA call depth to prevent `FCX` CSA pool exhaustion traps.
  - Only `panic = "abort"` is permitted. Stack unwinding across hardware CSA chains is unsupported for safety-critical builds.
  - Interrupt Service Routines (ISRs) return via `rfe` rather than `ret` and save/restore lower context if clobbering caller-saved registers.

## 3. TriCore EABI Calling Convention

- **Scalar integers / floats (`<= 32` bits)**: Passed in `d4`, `d5`, `d6`, `d7` in order; additional scalars spill to the stack (4-byte aligned slots).
- **64-bit scalars (`i64`, `u64`, `f64`)**: Passed in even/odd pairs `e4` (`d4:d5`) or `e6` (`d6:d7`). Note that allocating `d4` blocks `e4` (forcing a subsequent `i64` into `e6`). If neither pair is available, the 64-bit value spills to the stack.
- **Pointers & references**: Passed **independently** in `a4`, `a5`, `a6`, `a7`; additional pointers spill to the stack.
- **Aggregates (`struct` / `enum`)**:
  - Aggregates `<= 4` bytes (or `<= 8` bytes depending on exact scalar/pointer composition) are passed in registers per EABI rules.
  - Larger aggregates (`> 8` bytes) are passed indirectly via a pointer in `a4`–`a7` (or stack), and large returns use an `sret` pointer passed in `a4` (returned in `a2`).
- **Return Values**:
  - Pointers in `a2`.
  - 32-bit scalars in `d2`.
  - 64-bit scalars in `e2` (`d2:d3`).

## 4. Atomics & Memory Barriers

- `max-atomic-width = 32` (`core::sync::atomic::Atomic*` up to 32-bit).
- Lowered using TriCore `cmpswap.w`, `swapmsk.w`, and `ldmst` instructions.
- `Acquire` / `Release` / `SeqCst` orderings emit `dsync` (data synchronization) and `isync` (instruction synchronization) barriers as required by the TriCore memory model.

## 5. ELF Metadata & Vendor Toolchain Interop

- **ELF Machine**: `EM_TRICORE = 44` (`0x2C`), `EI_CLASS = ELFCLASS32`, `EI_DATA = ELFDATA2LSB`.
- **Linker Interop (Infineon ADS / TASKING)**:
  - RustAuto LLD scripts (`bsp/tricore-tc3xx/memory.x`) mirror AURIX `PFLASH0` (`0x8000_0000`) and `DSPR0` (`0x7000_0000`) with a 64-byte aligned `.csa` region (`__CSA_BEGIN` / `__CSA_END`).
  - See `bsp/tricore-tc3xx/README.md` for mapping Rust sections into TASKING `.lsl` linker script groups and debugging in ADS / winIDEA / Lauterbach TRACE32.
