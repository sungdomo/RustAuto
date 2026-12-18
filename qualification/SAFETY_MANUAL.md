# RustAuto Compiler Safety Manual (ISO 26262-8 Clause 11 — TCL3 Draft)

This Safety Manual defines the verified toolchain configuration, mandatory compiler flags, ABI contracts, floating-point semantics, and known limitations for **RustAuto** targeting **Infineon AURIX TriCore** and **Renesas RH850** automotive MCUs.

## 1. Qualified Toolchain Baseline

- **Frontend / Compiler Driver**: `rustc` pinned to upstream tag `1.100.0` (staged with `patches/rust-1.100-rustauto.patch`).
- **Backend / Code Generator**: LLVM `llvmorg-22.1.8` with out-of-tree `TriCore` and `RH850` backends (`llvm-targets/TriCore`, `llvm-targets/RH850`).
- **Linker**: Upstream LLD (`LLD 22.1.8`, installed as `rust-lld`) with TriCore (`EM_TRICORE = 44`) and RH850 (`EM_V800 = 36`, `EF_RH850_ABI`) support (`patches/llvm-22-rustauto.patch`).
- **Supported Targets**:
  - `tricore-tc162-unknown-none-eabi` (Infineon AURIX TC2xx / TC3xx, `-mcpu=tc37x`, `+tc162,+fpu`)
  - `tricore-tc18-unknown-none-eabi` (Infineon AURIX TC4xx, `-mcpu=tc49x`, `+tc18,+fpu`)
  - `rh850-g3m-unknown-none-eabi` (Renesas RH850/F1x, `-mcpu=rh850g3m`, `+g3m,+fpu`)
  - `rh850-g4mh-unknown-none-eabi` (Renesas RH850/U2x / E2x, `-mcpu=rh850g4mh`, `+g4mh,+fpu,+simd,+hv`)
- **Sysroot Crates**: `core`, `compiler_builtins`, and `alloc` built from pinned upstream Rust `1.100.0` sources.

## 2. Mandatory Safety Build Configuration

Safety-related projects **MUST**:
1. Build with `#![no_std]` and `-C panic=abort` (unwinding across C/AUTOSAR ISR or CSA boundaries is unsupported).
2. Explicitly select overflow semantics:
   - Default debug/safety checks (`-C overflow-checks=yes`), OR explicitly document wrapping arithmetic where wraparound is intended (`wrapping_*`).
3. Verify across the same optimization level (`-C opt-level=0`, `-C opt-level=2`, or `-C opt-level=z`) used for target certification (`test-opt-levels` covers all 4 targets x 3 optimization levels).
4. Enable reproducible and stack-budget metadata flags in safety releases:
   - `--remap-path-prefix=$(pwd)=/src` (bit-identical output verified via `cmp -s`)
   - `-Z emit-stack-sizes` (`.stack_sizes` emission for static worst-case stack budgeting)
5. Emit DWARF debug info (`-g`) during integration builds and run `llvm-dwarfdump --verify` cleanly against linked ELFs before debugger import (**Infineon ADS / TRACE32 / UDE** and **Renesas CS+ / e² studio**).

## 3. Floating-Point (`+fpu`) & Math Policy

- **`f32` (Hardware Single-Precision FPU)**:
  - Enabled on all four targets (`+fpu`).
  - **TriCore**: Generates `add.f`, `sub.f`, `mul.f`, `div.f`, `madd.f`, `cmp.f`, `ftoiz`, `itof`, `utof`, `ftouz`. All `f32 as i32` / `f32 as u32` casts use round-toward-zero (`ftoiz`/`ftouz`); NaN and ordered/unordered IEEE-754 comparisons map all 16 SelectionDAG condition codes via the 4-bit `cmp.f` status mask (`LT=1, EQ=2, GT=4, UNORD=8`). Hardware integer `div`/`div.u` are also enabled for 32-bit `sdiv`/`srem`/`udiv`/`urem`.
  - **RH850**: Generates `addf.s`, `subf.s`, `mulf.s`, `divf.s`, `fmaf.s`, `absf.s`, `negf.s`, `sqrtf.s`, `trncf.sw`, `cvtf.ws`, `trncf.suw`, `cvtf.uws`, and `cmpf.s` + `trfsr` (routing FPSR CC0 through `PSW.Z` for branches and `setf`). Hardware integer `divq`/`divqu` are enabled for 32-bit `sdiv`/`srem`/`udiv`/`urem`.
- **`f64` (Software IEEE-754)**:
  - Both targets soften `f64` operations to integer register pairs and `compiler_builtins` soft-float routines. Safety code requiring deterministic hard-real-time latency should restrict hot loops to `f32` or fixed-point arithmetic.
- **Other Transcendental & Non-Hardware Ops**:
  - `floor`/`ceil`, trig, and `frem` (plus `sqrt.f` on TriCore) are expanded to software libcalls.

## 4. Vendor ABI & Startup Contract

- **TriCore EABI (TASKING / HighTec / ADS Interop)**:
  - Pointers passed in `a4`–`a7`, returned in `a2`; 32-bit integers and `f32` scalars passed in `d4`–`d7`, returned in `d2`.
  - 64-bit scalars (`i64`/`u64`) align to even extended data register pairs (`d4:d5` or `d6:d7`), leaving `d5` available for subsequent 32-bit scalar backfill per TriCore EABI.
  - Startup code (`bsp/tricore-tc3xx/start_qemu.s`) MUST initialize the CSA linked list (`PCXI`/`FCX`/`LCX`) and copy `.data` from Flash (`LMA`) to RAM (`VMA`) + zero `.bss` before calling `rust_main`.
- **RH850 CC-RH ABI (Renesas CS+ / e² studio Interop)**:
  - Arguments passed in `r6`–`r9`, returned in `r10` (`r10:r11` for 64-bit).
  - 64-bit scalars align to even register pairs (`r6:r7` or `r8:r9`); if an odd register (`r7`) is skipped to align a 64-bit pair or a 64-bit argument spills to stack, subsequent register backfill is disabled per Renesas CC-RH.
  - Startup code (`bsp/rh850-u2x/start.s`) MUST reserve reset/exception vectors (avoiding `.text` overlap with `0x00000000`), copy `.data`, zero `.bss`, and set `sp` (`r3`) before `rust_main`.

## 5. Interrupts, Critical Sections & Memory Ordering

- Available privileged/interrupt instructions verified in LLVM MC & AsmParser:
  - TriCore: `disable`, `enable`, `rfe`, `dsync`, `isync`, `mtcr`.
  - RH850: `di`, `ei`, `eiret`, `syncm`, `syncp`, `ldl.w`, `stc.w`.
- Any `core::arch::asm!` critical-section wrapper must preserve clobber contracts and avoid panicking while interrupts are disabled.
- `core::sync::atomic::fence` lowers to `dsync` (TriCore) and `syncm` (RH850).
- Hardware single-copy / multi-core atomics up to 32 bits (`max_atomic_width = 32`):
  - **TriCore**: 8/16/32-bit atomic loads/stores map directly to `ld.*`/`st.*` bracketed by `dsync`; 32-bit `swap` lowers to native `swap.w`; 32-bit CAS lowers natively to `cmpswap.w`; `fetch_*` and 8/16-bit RMWs expand to masked CAS loops over `cmpswap.w` + `dsync`.
  - **RH850**: 8/16/32-bit atomic loads/stores map directly to `ld.*`/`st.*` bracketed by `syncm`; 32-bit `swap` and CAS lower natively to `ldl.w`/`stc.w` LL/SC retry loops; `fetch_*` and 8/16-bit RMWs expand via CAS loops over `ldl.w`/`stc.w` + `syncm`.

## 6. Known Limitations & Mitigations (Phase 4a Draft — see `qualification/KNOWN_BUGS.md`)

| ID | Component | Limitation / Scope | Required Mitigation |
| :--- | :--- | :--- | :--- |
| KL-01 | Hardware Execution | Automated CI executes TriCore on `qemu-system-tricore` (`tc37x`); RH850 ELF/DWARF/ASM is verified statically (`llvm-dwarfdump`, `gdb-multiarch`, `readelf`), not yet executed on RH850 ISS or EVB. | Do not claim ASIL D target qualification until Renesas RH850 ISS and physical AURIX TC3xx / RH850 EVB test runs pass. |
| KL-02 | 64-bit Atomic Width | Native hardware atomics cover 8-, 16-, and 32-bit types (`max_atomic_width = 32`). 64-bit atomic intrinsics exceed 32 bits and lower to `__atomic_*_8` runtime libcalls. | Restrict hardware-atomic interop to `<= 32`-bit atomics, or link `crates/rustauto-atomic64` (interrupt-disabled `disable`/`dsync`/`enable` and `di`/`syncm`/`ei` critical-section `__atomic_*_8` runtime shim for single-core MCUs). |
| KL-03 | Code-Size / Dual-Issue | Phase 3c enables TriCore 16-bit compressed ISA (`-Oz`), RH850 `prepare`/`dispose` frames + `sld.w`/`sst.w`, and TC1.8 / G4MH dual-issue `SchedMachineModel`. Phase 4a runs a CoreMark-style benchmark kernel on `qemu-system-tricore` and tracks `.text*` size across all 4 targets; commercial hardware baselines remain to be measured. | Validate Flash/RAM budgets against target MCU linker map before release freeze. |
