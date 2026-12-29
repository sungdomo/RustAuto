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
  - For safety-critical ASIL D `#![no_std]` builds (`*-unknown-none-eabi`), `panic = "abort"` is mandatory to guarantee zero exception-handling overhead and deterministic latency. For hosted-style target `std` (`*-unknown-rustauto-eabi`, `KB-005`) and C++17 (`-fexceptions`, `KB-007`) builds, TriCore hardware CSA + Itanium DWARF `.eh_frame` unwinding (`runtime/c/src/unwind_core.cpp`, handling TC1.8 `PCXI.UL` bit 20 vs TC1.6.2 bit 22) is supported and verified on live AURIX TC4D9XP silicon and QEMU `tc37x`.
  - Interrupt Service Routines (ISRs) return via `rfe` rather than `ret` and save/restore lower context if clobbering caller-saved registers.

## 3. TriCore EABI Calling Convention

- **Scalar integers / floats (`<= 32` bits)**: Passed in `d4`, `d5`, `d6`, `d7` in order; additional scalars spill to the stack (4-byte aligned slots).
- **64-bit scalars (`i64`, `u64`, `f64`)**: Passed in even/odd pairs `e4` (`d4:d5`) or `e6` (`d6:d7`). Note that allocating `d4` blocks `e4` (forcing a subsequent `i64` into `e6`). If neither pair is available, the 64-bit value spills to the stack.
- **Pointers & references**: Passed **independently** in `a4`, `a5`, `a6`, `a7`; additional pointers spill to the stack.
- **Aggregates (`struct` / `enum`) — Verified Clang ↔ `rustc` Parity**:
  - Zero-sized aggregates are ignored.
  - Single-pointer aggregates (`<= 32` bits, e.g. `struct PtrWrap { int *p; }`) pass/return directly in `a4`–`a7` / `a2`.
  - Other aggregates `<= 32` bits are coerced to `i32` (`d4`–`d7` / `d2`).
  - Aggregates `33..=64` bits (including mixed `{ ptr, i32 }`, `{ i32, ptr }`, `{ ptr, ptr }`, `{ u32, u32 }`) are coerced to `i64` in even extended data pairs (`e4`, `e6`, or `e2` return) identically in both Clang (`clang/lib/CodeGen/Targets/TriCore.cpp`) and `rustc` (`rustc_target/src/callconv/tricore.rs`).
  - Larger aggregates (`> 64` bits) are passed indirectly via a pointer in `a4`–`a7` (or stack), and large returns use an `sret` pointer passed in `a4` (returned in `a2`).
- **Interrupt Attributes, Vendor Pragmas & Non-Local Jumps**:
  - Clang C/C++: `__attribute__((interrupt("isr"|"trap"|"hv")))` emits `svlcx` / `rslcx` + `rfe` (or `rfh` when `+hv` is enabled; falls back to `rfe` on targets without `+hv`).
  - Clang Vendor Pragmas (verified in `tests/lit/Clang/pragma-section.c` and `tests/lit/Clang/pragma-align-noclear.c`):
    - **TASKING VX-toolset**: `#pragma section code|farrom|fardata|farbss "<name>"` with nested `#pragma section [kind] restore`, `#pragma align <N>` / `#pragma align restore`, and `#pragma noclear` / `#pragma endnoclear` / `#pragma clear` (emits `.noinit` `@nobits`).
    - **HighTec AURIX GCC**: `#pragma section "<name>" <flags> [align]` (supporting `ax`, `a`, `aw`, `awB`, `awc` noclear, `aws` small data `a0`, `awz` zero/near data) and bare `#pragma section` to restore defaults.
  - Rust (`rustc`): `extern "tricore-interrupt"`, `extern "tricore-interrupt-trap"`, and `extern "tricore-interrupt-hv"` map directly to LLVM `"interrupt"="isr"`, `"trap"`, and `"hv"`, emitting `svlcx` / `rslcx` + `rfe` (or `rfh` when `+hv` is enabled, falling back to `rfe` without `+hv`) without a nested `call` trampoline or extra 64-byte CSA frame. Interrupt functions must accept zero arguments, return `()` or `!`, and cannot be called directly from normal Rust code.
  - Bare-metal `setjmp`/`longjmp` unwinds intermediate CSA frames back onto `FCX`, restores exact caller `PSW` (including `CDC`), `PCXI`, and outer `A11`, and resumes via `ji a3`.
- **Return Values**:
  - Pointers in `a2`.
  - 32-bit scalars in `d2`.
  - 64-bit scalars in `e2` (`d2:d3`).

## 4. Atomics, Small Data Area & Memory Barriers

- `max-atomic-width = 32` (`core::sync::atomic::Atomic*` up to 32-bit).
- Lowered using TriCore `cmpswap.w`, `swap.w`, `swapmsk.w`, and `ldmst` instructions.
- `Acquire` / `Release` / `SeqCst` orderings emit `dsync` (data synchronization) and `isync` (instruction synchronization) barriers as required by the TriCore memory model.
- Multi-core 64-bit atomics (`crates/rustauto-atomic64`) use a 16-bucket hashed `swap.w` + `dsync` spinlock table with IRQ-state-preserving `disable`/`restore`.
- All four Small Data Area bases are emitted by LLVM and linked by LLD: `A0` (`_SMALL_DATA_`, `R_TRICORE_16SM`, `.sdata`/`.sbss`), `A1` (`_SMALL_DATA2_`, `R_TRICORE_16SB`, `.sdata2`/`.sbss2`/`.srodata`/`.zrodata`), `A8` (`_SMALL_DATA3_`, `R_TRICORE_16S2`, `.sdata3`/`.sbss3`/`.a8data`), and `A9` (`_SMALL_DATA4_`, `R_TRICORE_16S3`, `.sdata4`/`.sbss4`/`.a9data`).

## 5. ELF Metadata & Vendor Toolchain Interop

- **ELF Machine**: `EM_TRICORE = 44` (`0x2C`), `EI_CLASS = ELFCLASS32`, `EI_DATA = ELFDATA2LSB`.
- **Linker Interop (Infineon ADS / TASKING)**:
  - RustAuto LLD scripts (`bsp/tricore-tc3xx/memory.x`) mirror AURIX `PFLASH0` (`0x8000_0000`) and `DSPR0` (`0x7000_0000`) with a 64-byte aligned `.csa` region (`__CSA_BEGIN` / `__CSA_END`).
  - See `bsp/tricore-tc3xx/README.md` for mapping Rust sections into TASKING `.lsl` linker script groups and debugging in ADS / winIDEA / Lauterbach TRACE32.
