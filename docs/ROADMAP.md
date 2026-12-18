# RustAuto Engineering Roadmap

## Phase 0 — Specification, Verification Harness & Target Skeletons (Current)
- [x] Standalone workspace layout, `Makefile`, and offline `std`-only verification crates.
- [x] `rustc` target specification JSONs for TriCore (`TC1.6.2`, `TC1.8`) and RH850 (`G3M`, `G4MH`).
- [x] LLVM 22 TableGen skeletons (`TriCore.td`, `RH850.td`) verified across all 6 `llvm-tblgen` generator modes.
- [x] ABI oracle & C/Rust FFI test generator (`rustauto-abi-harness`) for TriCore EABI and Renesas CC-RH.
- [x] ELF32 builder/validator (`rustauto-elf`) and live `qemu-system-tricore` (`tc37x`) execution smoke runner (`rustauto-qemu-runner`).

**Exit Gate**: `make all` passes offline on clean host tools (`llvm-tblgen 22`, `cargo test --workspace`, QEMU TriCore smoke test).

---

## Phase 1 — Upstream LLVM 22 & `rustc` Bring-Up + Minimal `no_std` (Months 1–4)
- Clone pinned `llvm-project` (LLVM 22.x) and `rust` (1.100.x) via `scripts/sync-upstream.sh --confirm`.
- Complete TriCore ISA bit encodings in `TriCoreInstrInfo.td` against Infineon TC1.6.2/TC1.8 Volume 2 manuals (`TODO(ISA-ref)` items).
- Implement `TriCoreTargetMachine`, `TriCoreISelLowering`, `TriCoreFrameLowering` (hardware CSA upper-context awareness + stack frames), and `TriCoreAsmPrinter` (Phase 1 assembly emission).
- Compile `#![no_std]` + `#![no_main]` Rust crates (arithmetic, control flow, MMIO `volatile`, structs, static globals) and run automated CI tests on `qemu-system-tricore` (`tc27x`, `tc37x`) and TriBoard hardware.
- Begin RH850 `RH850InstrInfo.td` full encoding lock-in against Renesas RH850 ISA manual and implement `RH850ISelLowering` + `prepare`/`dispose` frame lowering.

**Exit Gate**: `rustc` compiles `no_std` Rust functions to TriCore and RH850 assembly/objects passing differential C↔Rust ABI tests against TASKING / CC-RH.

---

## Phase 2 — Full `core`, `compiler-builtins`, & Direct ELF Emission (Months 4–9)
- Implement `TriCoreMCCodeEmitter` / `TriCoreELFObjectWriter` and `RH850MCCodeEmitter` / `RH850ELFObjectWriter` with verified vendor relocations (`R_TRICORE_*`, `R_RH850_*`).
- Emit full DWARF v4/v5 debug info and verify source-level stepping and variable inspection in **Infineon ADS / TRACE32 / UDE** and **Renesas CS+ / e² studio / E2 Emulator**.
- Compile upstream Rust `core` and `compiler-builtins` (soft-float/FPU, 64-bit/128-bit math, `memcpy`/`memset`, atomics via `cmpswap.w`+`dsync`/`isync` and `ldl.w`/`stc.w`+`syncm`).
- Run `rustc` `tests/ui` & `tests/codegen` subset cross-compiled to QEMU TriCore and RH850 ISS / evaluation boards.

**Exit Gate**: Full `core` crate builds cleanly for all 4 targets; AUTOSAR MCAL C-driver interop demo boots on AURIX TriBoard and RH850 EVB.

---

## Phase 3 — Commercial Optimization & Safety Hardening (Months 9–15)
- Code-size optimization (`-Oz`) tuned to compete with TASKING and CC-RH (TriCore short 16-bit instruction selection, RH850 `prepare`/`dispose` and `sld`/`sst` via `ep`).
- Dual-issue scheduling model (`SchedMachineModel`) for TriCore TC1.8 and RH850 G4MH.
- Interrupt attributes, custom MPU section placement, stack + CSA depth analysis (`-Z emit-stack-sizes`), and bit-identical reproducible build verification across CI runners.

**Exit Gate**: CoreMark & AUTOSAR Flash-size benchmarks within target commercial budget; reproducible build CI gate green.

---

## Phase 4 — ISO 26262-8 Clause 11 Tool Qualification Kit (Pre-Release)
- Freeze LTS `rustc` + LLVM 22 release branch; publish Tool Classification (TCL3) & Safety Manual.
- Run full Qualification Validation Suite across `-O0`, `-O2`, `-Oz` on hardware + simulators.
- Publish Known-Bug Database, mitigation rules, and release traceability matrix per `qualification/TCL_PLAN.md`.
