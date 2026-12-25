# Renesas RH850 ABI & Board-Vendor Interoperability Specification

Target cores: **Renesas RH850 G3M / G3KH** (F1x, U2A) and **RH850 G4MH** (U2A/U2B/U2C).
Implemented ABI profile: **RH850 ELF-EABI**, with a verified compatible subset and documented FFI rules for **Renesas CC-RH (CS+ / e² studio)**, plus vendor delta notes for Green Hills (`ccrh850`) and HighTec.

## 1. Register Architecture

RH850 provides 32 general-purpose 32-bit registers (`r0`–`r31`):

| Register | DWARF ID | Conventional Alias | ELF-EABI Role |
| :--- | :--- | :--- | :--- |
| `r0` | `0` | `zero` | Hardwired zero |
| `r1`–`r2` | `1`–`2` | — | Assembler/scratch (caller-saved) |
| `r3` | `3` | `sp` | Stack Pointer |
| `r4` | `4` | `gp` | Global Pointer (small data area `.sdata`/`.sbss`) |
| `r5` | `5` | `tp` | Text Pointer (PIC/const offset base if enabled) |
| `r6`–`r9` | `6`–`9` | — | Argument registers (caller-saved) |
| `r10`–`r11` | `10`–`11` | — | Return value registers (`r10`, or `r10:r11` for 64-bit); scratch |
| `r12`–`r19` | `12`–`19` | — | Caller-saved scratch |
| `r20`–`r29` | `20`–`29` | — | Callee-saved registers |
| `r30` | `30` | `ep` | Element Pointer (short load/store `sld`/`sst` base) |
| `r31` | `31` | `lp` | Link Pointer (return address set by `jarl`) |

## 2. Implemented ABI Profile: RH850 ELF-EABI

RustAuto implements a single **RH850 ELF-EABI** calling convention across `rustc` and `clang`/`clang++` (defined in `llvm-targets/RH850/RH850CallingConv.td`). For RH850, the Clang driver only parses `-mcpu=` (`rh850g3m`, `rh850g3kh`, `rh850g4mh`, `rh850g4mh-fxu`, per `getRH850MultilibFlags` in `patches/llvm-22-rustauto.patch`) and does not provide any ABI-selection CLI option.

- **Arguments**: First 4 word-sized arguments (scalars and pointers uniformly share GPRs) pass in `r6`, `r7`, `r8`, `r9`.
- **64-bit Arguments (`i64`, `u64`, `f64`)**: Always consume an even-aligned consecutive register pair (`r6:r7` or `r8:r9`). When a 64-bit argument follows an odd number of 32-bit arguments (e.g., `r6` is occupied), `r7` is skipped and the 64-bit value is placed in `r8:r9`; if no even pair remains, it spills to the stack.
- **Stack Spill**: 4-byte aligned stack slots above `sp` (`[r3+0]`, `[r3+4]`, ...) once argument registers are exhausted.
- **Return Values**: 32-bit values and pointers return in `r10`; 64-bit scalars and `<= 8B` structs return directly in `r10:r11` (little-endian: `r10` = low 32 bits, `r11` = high 32 bits). Structs larger than 8 bytes return via a hidden `sret` pointer.
- **Variadic Functions**: Stack-only varargs (`CC_RH850_VarArg`).
- **Symbol Naming**: Unprefixed ELF symbols (`sym`, without a leading underscore).
- **Callee-Saved Set**: `r20`–`r29` and `r31` (`lp`).

### Verified Renesas CC-RH V2.08.00 Compatible Subset

Automated vendor ABI verification in `qualification/ABI_INTEROP.md` (`scripts/test-vendor-abi.py`) confirms identical register and stack lowering between **Renesas CC-RH V2.08.00** and **RustAuto ELF-EABI** for the following six cases:

| ABI Case | CC-RH V2.08.00 & RustAuto ELF-EABI |
| :--- | :--- |
| `r6`–`r9` scalar arguments -> `r10` return | Identical |
| 6-argument stack spill (`[r3+0]`, `[r3+4]`) | Identical |
| `f32` (`addf.s r7, r6, r10`) | Identical |
| `f64` even-aligned (`addf.d r8, r6, r10`) | Identical |
| `<= 8B` `Pair` struct argument (`r6`, `r7` -> `r10`) | Identical |
| `<= 8B` `MixedPI` struct argument (`0[r6] + r7` -> `r10`) | Identical |

### Documented CC-RH V2.08.00 vs. ELF-EABI Divergences & Mandatory FFI Workarounds

Automated tests in `qualification/ABI_INTEROP.md` programmatically assert four breaking divergences between Renesas CC-RH V2.08.00 and RustAuto ELF-EABI. When interoperating across a CC-RH / RustAuto boundary, engineers **MUST** follow the rules mandated in `qualification/SAFETY_MANUAL.md`:

| Divergence | CC-RH V2.08.00 | RustAuto ELF-EABI | Mandatory FFI Workaround (`qualification/SAFETY_MANUAL.md`) |
| :--- | :--- | :--- | :--- |
| **Leading `_` symbol prefix** | `_sym` | `sym` | Use `#[link_name = "_sym"]` in Rust FFI declarations when targeting CC-RH symbols. |
| **64-bit arg after 32-bit arg** | Unaligned `r7:r8` | Even-aligned `r8:r9` (`r7` skipped) | Use explicit pointer/wrapper shims or avoid odd-offset 64-bit parameters across boundaries. |
| **`<= 8B` struct return** | Hidden `sret` pointer in `r6` | Direct in `r10:r11` | Return `<= 8B` structs via explicit out-pointer parameters across boundaries. |
| **Variadic functions** | Callee pushes `r7..r9` register save area | Stack-only varargs | Do not call variadic functions directly across CC-RH / ELF-EABI boundaries. |

### Vendor ABI Delta Notes (Green Hills & HighTec)
- **Green Hills (`ccrh850`)** and **HighTec** differ in `r20`–`r29` vs `r25`–`r29` small-data/thread-pointer reservations, `r4`/`r5` (`gp`/`tp`) initialization conventions, and 64-bit register pair alignment rules.
- RustAuto does not implement alternate vendor ABI modes; cross-toolchain integration with Green Hills or HighTec must be restricted to the shared register/stack conventions or wrapped in explicit C shims.

## 3. Code Density, Atomics, and Core Variants

- **Variable-Length Instructions**: 16-bit, 32-bit, and 48-bit encodings.
  - Prologue/epilogue compression via `prepare` and `dispose` is critical for automotive Flash footprint parity with CC-RH.
- **Atomics (`max-atomic-width = 32`)**:
  - Lowered to Load-Linked / Store-Conditional (`ldl.w` / `stc.w`) retry loops.
  - Memory ordering barriers emit `syncm` (memory sync) and `syncp` (pipeline sync).
- **G3M / G3KH vs. G4MH**:
  - **G3M / G3KH**: Single-issue (or limited superscalar), optional single-precision FPU (`+fpu`).
  - **G4MH**: Dual-issue pipeline scheduling, single/double-precision FPU, SIMD extensions (`+simd`), and hardware hypervisor instructions (`hvcall` / `hvtrap` via `+hv`).

## 4. ELF Metadata & Vendor Toolchain Interop

- **ELF Machine**: `EM_V800 = 36` (`0x24`) with RH850 architecture `e_flags` (`0x101501` for G3M/G3KH, `0x301501` for G4MH, `0x301505` for G4MH FXU), `EI_CLASS = ELFCLASS32`, `EI_DATA = ELFDATA2LSB`.
- **Linker Interop (`lld` vs. Renesas `rlink`)**:
  - RustAuto `lld` (`rust-lld`) **rejects Renesas CC-RH `.obj` files** because CC-RH emits proprietary relocation type `100` (`unknown relocation (Unknown (100)) against symbol .text`, verified in `qualification/ABI_INTEROP.md`).
  - Per `qualification/SAFETY_MANUAL.md`, do not pass CC-RH `.obj` files to `lld`. Instead, link CC-RH objects together with RustAuto static libraries/objects using **Renesas `rlink`**, or recompile shared C modules with **RustAuto `clang`** (`--target=rh850-unknown-none-eabi -mcpu=...`).
- **Debugger Interop (Renesas CS+ / e² studio / TRACE32)**:
  - DWARF register IDs map 1:1 to `r0`–`r31` (`0..31`) plus FPU/system registers.
  - See `bsp/rh850-u2x/README.md` for mapping LLD sections to Renesas `rlink` `-start` section addresses and debugging via E2 Emulator / TRACE32.
  - See `qualification/ABI_INTEROP.md` for the automated CC-RH V2.08.00 interop report and `qualification/SAFETY_MANUAL.md` for the full safety and FFI contract.
