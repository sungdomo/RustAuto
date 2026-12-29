# Renesas RH850 ABI & Board-Vendor Interoperability Specification

Target cores: **Renesas RH850 G3M / G3KH** (F1x, U2A) and **RH850 G4MH** (U2A/U2B/U2C).
Implemented ABI profiles: default **RH850 ELF-EABI** and opt-in native **Renesas CC-RH ABI** (`-mabi=ccrh` / `rh850-*-unknown-none-ccrh` for **Renesas CS+ / e² studio**), plus vendor delta notes for Green Hills (`ccrh850`) and HighTec.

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

## 2. Implemented ABI Profiles: RH850 ELF-EABI (Default) & Opt-In Native CC-RH (`-mabi=ccrh`)

RustAuto implements two RH850 calling conventions across `rustc` and `clang`/`clang++` (defined in `llvm-targets/RH850/RH850CallingConv.td` and `Clang::RenderTargetOptions` in `patches/llvm-22-rustauto.patch`):

1. **Default RH850 ELF-EABI Profile** (`--target=rh850-unknown-none-eabi` / `-mabi=eabi` in Clang; `rh850-g3m-unknown-none-eabi` and `rh850-g4mh-unknown-none-eabi` in `rustc`):
   - **Arguments**: First 4 word-sized arguments (scalars and pointers uniformly share GPRs) pass in `r6`, `r7`, `r8`, `r9`.
   - **64-bit Arguments (`i64`, `u64`, `f64`)**: Always consume an even-aligned consecutive register pair (`r6:r7` or `r8:r9`). When a 64-bit argument follows an odd number of 32-bit arguments (e.g., `r6` is occupied), `r7` is skipped and the 64-bit value is placed in `r8:r9`; if no even pair remains, it spills to the stack.
   - **Stack Spill**: 4-byte aligned stack slots above `sp` (`[r3+0]`, `[r3+4]`, ...) once argument registers are exhausted.
   - **Return Values**: 32-bit values and pointers return in `r10`; 64-bit scalars and `<= 8B` structs return directly in `r10:r11` (little-endian: `r10` = low 32 bits, `r11` = high 32 bits). Structs larger than 8 bytes return via a hidden `sret` pointer.
   - **Variadic Functions**: Stack-only varargs (`CC_RH850_VarArg`).
   - **Symbol Naming**: Unprefixed ELF symbols (`sym`, without a leading underscore).
   - **Callee-Saved Set**: `r20`–`r29` and `r31` (`lp`).

2. **Opt-In Native Renesas CC-RH ABI Mode** (`-mabi=ccrh` or `--target=rh850-unknown-none-ccrh` in Clang/LLVM; `rh850-g3m-unknown-none-ccrh` and `rh850-g4mh-unknown-none-ccrh` in `rustc`):
   - **Driver & Target Selection**: Clang parses `-mabi=ccrh` (or defaults to `-target-abi ccrh` whenever the triple environment is `ccrh`, e.g., `--target=rh850-unknown-none-ccrh`) alongside `-mcpu=` (`rh850g3m`, `rh850g3kh`, `rh850g4mh`, `rh850g4mh-fxu`). In `rustc`, `rh850-g3m-unknown-none-ccrh` and `rh850-g4mh-unknown-none-ccrh` ship prebuilt `#![no_std]` sysroots (`core`, `compiler_builtins`, `alloc`, `profiler_builtins`, `rustauto_atomic64`, `rustauto_rh850`, `start.o`, `default.ld`) using `e-m:o` leading-underscore mangling and `llvm-abiname: "ccrh"`.
   - **CC-RH V2.08.00 Native Parity**: Matches Renesas CC-RH V2.08.00 without manual FFI shims across all four ABI rules: leading `_` symbol prefix (`_sym`), unaligned `r7:r8` 64-bit argument pairs after a 32-bit argument, hidden `sret` pointer in `r6` for `<= 8B` struct returns, and callee-saved `r7..r9` variadic register save areas.
   - **C/C++ Multilib Scope (`lib/clang-runtimes/`)**: Standalone C11/C++17 runtime multilibs in `lib/clang-runtimes/` (`multilib.yaml`) ship isolated archives for both **ELF-EABI** (`rh850/g3m`, `rh850/g4mh`, `rh850/g4mh-fxu`) and **CC-RH** (`rh850/g3m-ccrh`, `rh850/g4mh-ccrh`, `rh850/g4mh-fxu-ccrh`), selected automatically by `--target=rh850-unknown-none-ccrh` or `-mabi=ccrh` (and `-DRUSTAUTO_ABI=ccrh` in CMake).

### Verified Renesas CC-RH V2.08.00 Compatible Subset

Automated vendor ABI verification in `qualification/ABI_INTEROP.md` (`scripts/test-vendor-abi.py`) confirms identical register and stack lowering between **Renesas CC-RH V2.08.00** and both RustAuto RH850 ABI modes for the following six cases:

| ABI Case | CC-RH V2.08.00 & RustAuto |
| :--- | :--- |
| `r6`–`r9` scalar arguments -> `r10` return | Identical |
| 6-argument stack spill (`[r3+0]`, `[r3+4]`) | Identical |
| `f32` (`addf.s r7, r6, r10`) | Identical |
| `f64` even-aligned (`addf.d r8, r6, r10`) | Identical |
| `<= 8B` `Pair` struct argument (`r6`, `r7` -> `r10`) | Identical |
| `<= 8B` `MixedPI` struct argument (`0[r6] + r7` -> `r10`) | Identical |

### Opt-In CC-RH ABI Parity vs. Default ELF-EABI FFI Rules

Automated tests in `qualification/ABI_INTEROP.md` verify **4/4** native CC-RH parity rules under `-mabi=ccrh` / `rh850-*-unknown-none-ccrh`. When instead mixing **default ELF-EABI** (`rh850-*-unknown-none-eabi`) objects directly with CC-RH `.obj` files, engineers **MUST** bridge the four differences per `qualification/SAFETY_MANUAL.md`:

| ABI Rule | CC-RH V2.08.00 | RustAuto (`-mabi=ccrh` / `*-ccrh`) | RustAuto ELF-EABI (default) | ELF-EABI Boundary Workaround (`qualification/SAFETY_MANUAL.md`) |
| :--- | :--- | :--- | :--- | :--- |
| **Leading `_` symbol prefix** | `_sym` | `_sym` | `sym` | Use `#[link_name = "_sym"]` in Rust FFI declarations when mixing ELF-EABI with CC-RH symbols. |
| **64-bit arg after 32-bit arg** | Unaligned `r7:r8` | Unaligned `r7:r8` | Even-aligned `r8:r9` (`r7` skipped) | Use explicit pointer/wrapper shims or avoid odd-offset 64-bit parameters across ELF-EABI/CC-RH boundaries. |
| **`<= 8B` struct return** | Hidden `sret` pointer in `r6` | Hidden `sret` pointer in `r6` | Direct in `r10:r11` | Return `<= 8B` structs via explicit out-pointer parameters across ELF-EABI/CC-RH boundaries. |
| **Variadic functions** | Callee pushes `r7..r9` register save area | Callee pushes `r7..r9` register save area | Stack-only varargs | Do not call variadic functions directly across ELF-EABI / CC-RH boundaries. |

### Vendor ABI Delta Notes (Green Hills & HighTec)
- **Green Hills (`ccrh850`)** and **HighTec** differ in `r20`–`r29` vs `r25`–`r29` small-data/thread-pointer reservations, `r4`/`r5` (`gp`/`tp`) initialization conventions, and 64-bit register pair alignment rules.
- RustAuto implements RH850 ELF-EABI (default) and opt-in Renesas CC-RH ABI (`-mabi=ccrh`), not Green Hills or HighTec vendor ABI modes; cross-toolchain integration with Green Hills or HighTec must be restricted to shared register/stack conventions or wrapped in explicit C shims.

## 3. Code Density, Atomics, and Core Variants

- **Variable-Length Instructions**: 16-bit, 32-bit, and 48-bit encodings.
  - Prologue/epilogue compression via `prepare` and `dispose` is critical for automotive Flash footprint parity with CC-RH.
- **Atomics (`max-atomic-width = 32`)**:
  - Lowered to Load-Linked / Store-Conditional (`ldl.w` / `stc.w`) retry loops.
  - Memory ordering barriers emit `syncm` (memory sync) and `syncp` (pipeline sync).
- **Interrupt Attributes, Vendor Pragmas & Native Rust Interrupt ABIs**:
  - Clang C/C++: `__attribute__((interrupt("ei"|"fe"|"ei-bank"|"ei-nested")))` attaches LLVM `"interrupt"` (`"ei"`, `"fe"`, `"ei-bank"`, or `"ei-nested"`), saving only clobbered registers via `CSR_RH850_ISR_SaveList` / `CSR_RH850_ISR_BANK_SaveList` (plus `EIPC`/`EIPSW` bracketed by `ei`/`di` for `"ei-nested"`) and returning directly via `eiret`, `feret`, or `resbank` + `eiret`.
  - Clang Vendor Pragmas (verified in `tests/lit/Clang/pragma-interrupt-ccrh.c`, `tests/lit/Clang/pragma-section.c`, and `tests/lit/Clang/pragma-align-noclear.c`):
    - **Renesas CC-RH `#pragma interrupt`**: `#pragma interrupt <fn>[(options)]` supports bare EI handlers, `channel=<N>`, `enable=true|false` (nested EI with `EIPC`/`EIPSW` save/restore and `ei`/`di`), `fe` (FE-level `feret`), `using=bank` (register-banked `resbank` + `eiret`), and `fpu=true` (`FPSR` preservation via `stsr 6`/`ldsr 6`).
    - **Renesas CC-RH `#pragma section`**: `#pragma section text|const|data|bss <name>`, addressing-mode sections (`r0_disp16`, `r0_disp23`, `gp_disp16`, `gp_disp23`, `ep_disp16`, `ep_disp23`, `ep_disp32`), prefix-only `#pragma section <PREFIX>` (emitting `<PREFIX>.text`/`.const`/`.data`/`.bss`), and `#pragma section [kind] default`.
    - **TASKING & HighTec compatibility**: Clang also accepts TASKING (`#pragma section code|farrom|fardata|farbss`, `restore`, `#pragma align`, `#pragma noclear`/`#pragma endnoclear`/`#pragma clear`) and HighTec (`#pragma section "<name>" <flags> [align]`) MemMap.h pragmas on RH850 targets.
  - Rust (`rustc`): `extern "rh850-interrupt-ei"`, `extern "rh850-interrupt-fe"`, and `extern "rh850-interrupt-ei-bank"` lower to the same LLVM `"interrupt"` attributes without a `jarl` trampoline or unconditional 18-GPR spill. Interrupt functions must accept zero arguments, return `()` or `!`, and cannot be called directly from normal Rust code.
- **G3M / G3KH vs. G4MH**:
  - **G3M / G3KH**: Single-issue (or limited superscalar), optional single-precision FPU (`+fpu`).
  - **G4MH**: Dual-issue pipeline scheduling, single/double-precision FPU, SIMD extensions (`+simd`), and hardware hypervisor instructions (`hvcall` / `hvtrap` via `+hv`).

## 4. ELF Metadata & Vendor Toolchain Interop

- **ELF Machine**: `EM_V800 = 36` (`0x24`) with RH850 architecture `e_flags` (`0x101501` for G3M/G3KH, `0x301501` for G4MH, `0x301505` for G4MH FXU), `EI_CLASS = ELFCLASS32`, `EI_DATA = ELFDATA2LSB`.
- **Linker Interop (`lld` direct CC-RH linking & Renesas `rlink`)**:
  - RustAuto `lld` (`rust-lld`) **directly links Renesas CC-RH `.obj` files** by decoding and applying `R_V850_PC9` (relocation type `100` / `0x64`) and `R_V850_PC16U` (relocation type `95` / `0x5F`) alongside verified `EM_V800` relocations in `lld/ELF/Arch/RH850.cpp` (verified in `qualification/ABI_INTEROP.md`), while continuing to reject unverified relocation types in `RH850::getRelExpr`.
  - Teams targeting Renesas CC-RH interop can link `rh850-*-unknown-none-ccrh` Rust objects and `-mabi=ccrh` Clang objects directly with CC-RH `.obj` files via `lld`, or link static libraries with **Renesas `rlink`**.
- **Debugger Interop (Renesas CS+ / e² studio / TRACE32)**:
  - DWARF register IDs map 1:1 to `r0`–`r31` (`0..31`) plus FPU/system registers.
  - See `bsp/rh850-u2x/README.md` for mapping LLD sections to Renesas `rlink` `-start` section addresses and debugging via E2 Emulator / TRACE32.
  - See `qualification/ABI_INTEROP.md` for the automated CC-RH V2.08.00 interop report and `qualification/SAFETY_MANUAL.md` for the full safety and FFI contract.
