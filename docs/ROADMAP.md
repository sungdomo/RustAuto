# RustAuto Engineering Roadmap

## Phase 0 — Specification, Verification Harness & Target Skeletons
- [x] Standalone workspace layout, `Makefile`, and offline `std`-only verification crates.
- [x] `rustc` target specification JSONs for TriCore (`TC1.6.2`, `TC1.8`) and RH850 (`G3M`, `G4MH`).
- [x] LLVM 22 TableGen skeletons (`TriCore.td`, `RH850.td`) verified across all 6 `llvm-tblgen` generator modes.
- [x] ABI oracle & C/Rust FFI test generator (`rustauto-abi-harness`) for TriCore EABI and Renesas CC-RH.
- [x] ELF32 builder/validator (`rustauto-elf`) and live `qemu-system-tricore` (`tc37x`) execution smoke runner (`rustauto-qemu-runner`).

**Exit Gate**: `make all` passes offline on clean host tools (`llvm-tblgen 22`, `cargo test --workspace`, QEMU TriCore smoke test).

---

## Phase 1 — Upstream LLVM 22 & `rustc` Bring-Up + Minimal `no_std` (Months 1–4)
- [x] Clone pinned `llvm-project` (LLVM 22.1.8) and `rust` (1.101.0) via `scripts/sync-upstream.sh --confirm`.
- [x] Complete core TriCore ISA bit encodings in `TriCoreInstrInfo.td` verified on `qemu-system-tricore` (`tc37x`).
- [x] Implement `TriCoreTargetMachine`, `TriCoreISelLowering`, `TriCoreFrameLowering` (hardware CSA upper-context awareness + stack frames), and `TriCoreAsmPrinter` / direct MC ELF emission.
- [x] Compile `#![no_std]` + `#![no_main]` Rust crates (arithmetic, control flow, MMIO `volatile`, structs, static `.data`/`.bss` globals) and run automated CI tests on `qemu-system-tricore` (`tc37x`).
- [x] Implement RH850 `RH850InstrInfo.td` core ISA encodings, `RH850ISelLowering`, `RH850FrameLowering` (`prepare`/`dispose` frame compression), and `sld.w`/`sst.w`; [ ] lock remaining vendor-manual extensions against EVB hardware.

**Exit Gate**: `rustc` compiles `no_std` Rust functions to TriCore and RH850 assembly/objects; [x] 3-way C↔Rust vendor ABI tests verified on live TC4D9XP (AURIX GCC 11.3.1) and against Renesas CC-RH V2.08.00 (`qualification/ABI_INTEROP.md`); [ ] physical RH850 EVB execution (`KB-001`).

---

## Phase 2 — Full `core`, `compiler-builtins`, & Direct ELF Emission (Months 4–9)
- [x] Implement `TriCoreMCCodeEmitter` / `TriCoreELFObjectWriter` and `RH850MCCodeEmitter` / `RH850ELFObjectWriter` with vendor relocations (`R_TRICORE_*`, `R_RH850_*`) and upstream LLD (`rust-lld`) integration.
- [x] Emit DWARF debug info passing `llvm-dwarfdump --verify` and `gdb-multiarch` source-line checks; [x] verified live DWARF breakpoints and CSA unwinding on AURIX TC4D9XP via **winIDEA / iC7mini** (`scripts/hil-tc4d9-dwarf.py`); [ ] verify interactive `prepare`/`dispose` unwinding on **Renesas CS+ / e² studio / E2 Emulator** hardware (`KB-006`).
- [x] Compile upstream Rust `core`, `compiler-builtins`, and `alloc` for all 6 `#![no_std]` targets (4 `*-unknown-none-eabi` + 2 `rh850-*-unknown-none-ccrh`; plus full target `std` + `panic=unwind` on 4 `*-unknown-rustauto-eabi` targets; FPU/soft-float, 64-bit math, `memcpy`/`memset`, atomics via `dsync` and `ldl.w`/`stc.w`+`syncm`).
- [x] Execute `rustc` `#![no_std]` executables on `qemu-system-tricore` and live **AURIX TC4D9XP** silicon (incl. iLLD / TASKING interop `test-illd-interop.py` 10/10 PASS); [ ] boot RH850 EVB + ISS hardware (`KB-001`).

---

## Phase 3 — Commercial Optimization & Safety Hardening (Months 9–15)
- [x] Validate optimization matrix (`-O0`, `-O2`, `-Oz`), TriCore 16-bit compressed ISA (`add`/`sub`/`and`/`or`/`xor`/`ld.w`/`st.w`), and RH850 `prepare`/`dispose` + `sld.w`/`sst.w` + short `mov`/`add` encoding; [x] benchmarked CoreMark-style & vendor baselines on live TC4D9XP vs **AURIX GCC 11.3.1** (Clang/rustc `-O2` 1.62×/1.58× faster) and RH850 G4MH code size vs **Renesas CC-RH V2.08.00** (`qualification/BENCHMARKS.md`); [ ] collect RH850 hardware cycle counts (`KB-003`).
- [x] Dual-issue scheduling model (`SchedMachineModel`: `TC18Model` for TriCore TC1.8 and `RH850G4MHModel` for RH850 G4MH).
- [x] Hardware single-precision FPU (`+fpu`) and interrupt instructions (`disable`/`enable`/`rfe`, `di`/`ei`/`eiret`), stack depth analysis (`-Z emit-stack-sizes`), and bit-identical reproducible build verification (`make test-safety`).

---

## Phase 4 — ISO 26262-8 Clause 11 Tool Qualification Kit (Current)
- [x] Draft Safety Manual (`qualification/SAFETY_MANUAL.md`) and Traceability Matrix (`qualification/TRACEABILITY_MATRIX.md`) per `qualification/TCL_PLAN.md`; [ ] freeze LTS release branch after hardware sign-off.
- [x] Native multi-core 32-bit hardware atomics (`cmpswap.w`/`swap.w` + `dsync`, `ldl.w`/`stc.w` + `syncm`), host + `qemu-system-tricore` Compiler Validation Suite (`make test-validation`), and CoreMark-style benchmark kernel (`tests/validation/val_coremark_bench.rs`).
- [x] Draft Known-Bug Database (`qualification/KNOWN_BUGS.md`), audit `patches/*.patch`, and build bit-identical reproducible release packaging (`make package-release`).
- [x] Optional host-only polish: hardware 32-bit `div`/`div.u`/`divq`/`divqu`, `madd.f`/`fmaf.s`/`sqrtf.s`/`absf.s`/`negf.s`, `crates/rustauto-atomic64` 64-bit atomic shim, turnkey `scripts/install-toolchain.sh` + `examples/cargo-nostd-demo`, and `.github/workflows/rustauto-ci.yml`.
- [ ] Run full Qualification Validation Suite across `-O0`, `-O2`, `-Oz` on physical hardware + vendor simulators.
- [ ] Publish final ASIL D assessor sign-off package after physical hardware verification.
