CARGO ?= $(HOME)/.cargo/bin/cargo
RUSTC ?= $(HOME)/.cargo/bin/rustc
RUSTC_STAGE1 ?= upstream/rust/build/x86_64-unknown-linux-gnu/stage1/bin/rustc
LLVM_TBLGEN ?= /usr/bin/llvm-tblgen
LLVM_INC ?= /usr/include/llvm-22
LLC ?= build/llvm/bin/llc

TBLGEN_MODES := \
	-gen-register-info \
	-gen-callingconv \
	-gen-instr-info \
	-gen-subtarget \
	-gen-asm-writer \
	-gen-emitter \
	-gen-dag-isel

.PHONY: all check-env verify-tblgen build-llc test-codegen test-rustc test-core test qemu-smoke clean

all: check-env verify-tblgen test

check-env:
	bash scripts/check-env.sh

verify-tblgen:
	@mkdir -p build/tblgen/TriCore build/tblgen/RH850
	@set -e; for mode in $(TBLGEN_MODES); do \
		out_name=$$(echo "$$mode" | sed 's/^-gen-//'); \
		echo "[llvm-tblgen TriCore] $$mode"; \
		$(LLVM_TBLGEN) $$mode -I llvm-targets/TriCore -I $(LLVM_INC) \
			llvm-targets/TriCore/TriCore.td \
			-o build/tblgen/TriCore/TriCoreGen$${out_name}.inc; \
		test -s build/tblgen/TriCore/TriCoreGen$${out_name}.inc; \
		echo "[llvm-tblgen RH850] $$mode"; \
		$(LLVM_TBLGEN) $$mode -I llvm-targets/RH850 -I $(LLVM_INC) \
			llvm-targets/RH850/RH850.td \
			-o build/tblgen/RH850/RH850Gen$${out_name}.inc; \
		test -s build/tblgen/RH850/RH850Gen$${out_name}.inc; \
	done
	@echo "TableGen verification passed for TriCore and RH850."

test:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test --workspace

qemu-smoke:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test -p rustauto-qemu-runner -- --nocapture

build-llc:
	@if [ ! -f build/llvm/CMakeCache.txt ]; then \
		cmake -S upstream/llvm-project/llvm -B build/llvm \
			-DCMAKE_BUILD_TYPE=Release \
			-DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ \
			-DLLVM_USE_LINKER=lld \
			-DLLVM_TARGETS_TO_BUILD="" \
			-DLLVM_EXPERIMENTAL_TARGETS_TO_BUILD="TriCore;RH850" \
			-DLLVM_ENABLE_PROJECTS="" \
			-DLLVM_INCLUDE_TESTS=OFF \
			-DLLVM_INCLUDE_BENCHMARKS=OFF \
			-DLLVM_INCLUDE_EXAMPLES=OFF; \
	fi
	cmake --build build/llvm --target llc -j$$(nproc)

test-codegen:
	@test -x $(LLC) || (echo "ERROR: $(LLC) not built; run 'make build-llc' first." >&2; exit 1)
	@$(LLC) --version | grep -q "tricore"
	@$(LLC) --version | grep -q "rh850"
	@mkdir -p build/codegen
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm tests/codegen/tricore_smoke.ll -o build/codegen/tricore_smoke.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/tricore_smoke.ll -o build/codegen/tricore_smoke.o
	readelf -h build/codegen/tricore_smoke.o | grep -q "Siemens Tricore"
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm tests/codegen/rh850_smoke.ll -o build/codegen/rh850_smoke.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_smoke.ll -o build/codegen/rh850_smoke.o
	readelf -h build/codegen/rh850_smoke.o | grep -q "Renesas V850 (using RH850 ABI)"
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(RUSTC) --emit=llvm-ir -O --crate-type=lib tests/codegen/basic_math.rs -o build/codegen/basic_math.ll
	grep -v '^target \(datalayout\|triple\)' build/codegen/basic_math.ll > build/codegen/basic_math.notarget.ll
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm build/codegen/basic_math.notarget.ll -o build/codegen/basic_math.tricore.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj build/codegen/basic_math.notarget.ll -o build/codegen/basic_math.tricore.o
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm build/codegen/basic_math.notarget.ll -o build/codegen/basic_math.rh850.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj build/codegen/basic_math.notarget.ll -o build/codegen/basic_math.rh850.o
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm tests/codegen/tricore_phase1b.ll -o build/codegen/tricore_phase1b.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/tricore_phase1b.ll -o build/codegen/tricore_phase1b.o
	readelf -h build/codegen/tricore_phase1b.o | grep -q "Siemens Tricore"
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm tests/codegen/rh850_phase1b.ll -o build/codegen/rh850_phase1b.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_phase1b.ll -o build/codegen/rh850_phase1b.o
	readelf -h build/codegen/rh850_phase1b.o | grep -q "Renesas V850 (using RH850 ABI)"
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(RUSTC) --emit=llvm-ir -O --crate-type=lib tests/codegen/phase1b_control_mem.rs -o build/codegen/phase1b_control_mem.ll
	grep -v '^target \(datalayout\|triple\)' build/codegen/phase1b_control_mem.ll > build/codegen/phase1b_control_mem.notarget.ll
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm build/codegen/phase1b_control_mem.notarget.ll -o build/codegen/phase1b_control_mem.tricore.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj build/codegen/phase1b_control_mem.notarget.ll -o build/codegen/phase1b_control_mem.tricore.o
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm build/codegen/phase1b_control_mem.notarget.ll -o build/codegen/phase1b_control_mem.rh850.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj build/codegen/phase1b_control_mem.notarget.ll -o build/codegen/phase1b_control_mem.rh850.o
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(RUSTC) --emit=llvm-ir -O --crate-type=lib tests/codegen/phase2a_core_ops.rs -o build/codegen/phase2a_core_ops.ll
	grep -v '^target \(datalayout\|triple\)' build/codegen/phase2a_core_ops.ll > build/codegen/phase2a_core_ops.notarget.ll
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm build/codegen/phase2a_core_ops.notarget.ll -o build/codegen/phase2a_core_ops.tricore.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj build/codegen/phase2a_core_ops.notarget.ll -o build/codegen/phase2a_core_ops.tricore.o
	readelf -h build/codegen/phase2a_core_ops.tricore.o | grep -q "Siemens Tricore"
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm build/codegen/phase2a_core_ops.notarget.ll -o build/codegen/phase2a_core_ops.rh850.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj build/codegen/phase2a_core_ops.notarget.ll -o build/codegen/phase2a_core_ops.rh850.o
	readelf -h build/codegen/phase2a_core_ops.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Codegen tests passed for TriCore and RH850 (IR + Rust -> .s & .o)."

test-rustc:
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; build stage1 compiler/rustc first." >&2; exit 1)
	@$(RUSTC_STAGE1) --print target-list | grep -q "^tricore-tc162-unknown-none-eabi$$"
	@$(RUSTC_STAGE1) --print target-list | grep -q "^tricore-tc18-unknown-none-eabi$$"
	@$(RUSTC_STAGE1) --print target-list | grep -q "^rh850-g3m-unknown-none-eabi$$"
	@$(RUSTC_STAGE1) --print target-list | grep -q "^rh850-g4mh-unknown-none-eabi$$"
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=asm -O tests/rustc/bare_tricore_rh850.rs -o build/rustc/bare.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=obj -O tests/rustc/bare_tricore_rh850.rs -o build/rustc/bare.tricore.o
	readelf -h build/rustc/bare.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=asm -O tests/rustc/bare_tricore_rh850.rs -o build/rustc/bare.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=obj -O tests/rustc/bare_tricore_rh850.rs -o build/rustc/bare.rh850.o
	readelf -h build/rustc/bare.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=asm -O -C overflow-checks=no tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=obj -O -C overflow-checks=no tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.tricore.o
	readelf -h build/rustc/phase2a.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=asm -O -C overflow-checks=no tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=obj -O -C overflow-checks=no tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.rh850.o
	readelf -h build/rustc/phase2a.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Direct stage1 rustc tests passed for TriCore and RH850."

test-core:
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; build stage1 compiler/rustc first." >&2; exit 1)
	@mkdir -p build/sysroot build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o build/sysroot/libcore.tricore.rlib
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o build/sysroot/libcore.rh850.rlib
	readelf -h build/sysroot/libcore.tricore.rlib | grep -q "Siemens Tricore"
	readelf -h build/sysroot/libcore.rh850.rlib | grep -q "Renesas V850 (using RH850 ABI)"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/libcore.tricore.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o build/sysroot/libcompiler_builtins.tricore.rlib
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/libcore.rh850.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o build/sysroot/libcompiler_builtins.rh850.rlib
	readelf -h build/sysroot/libcompiler_builtins.tricore.rlib | grep -q "Siemens Tricore"
	readelf -h build/sysroot/libcompiler_builtins.rh850.rlib | grep -q "Renesas V850 (using RH850 ABI)"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/libcore.tricore.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.tricore.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/libcore.tricore.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.tricore.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.tricore.o
	readelf -h build/rustc/nostd_core_smoke.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/libcore.rh850.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.rh850.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/libcore.rh850.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.rh850.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.rh850.o
	readelf -h build/rustc/nostd_core_smoke.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Upstream core, compiler_builtins, and #![no_std] tests passed for TriCore and RH850."

clean:
	rm -rf build target
