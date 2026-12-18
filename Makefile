CARGO ?= $(HOME)/.cargo/bin/cargo
RUSTC ?= $(HOME)/.cargo/bin/rustc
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

.PHONY: all check-env verify-tblgen build-llc test-codegen test qemu-smoke clean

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
	@echo "Codegen tests passed for TriCore and RH850 (IR + Rust -> .s & .o)."

clean:
	rm -rf build target
