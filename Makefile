CARGO ?= $(HOME)/.cargo/bin/cargo
LLVM_TBLGEN ?= /usr/bin/llvm-tblgen
LLVM_INC ?= /usr/include/llvm-22

TBLGEN_MODES := \
	-gen-register-info \
	-gen-callingconv \
	-gen-instr-info \
	-gen-subtarget \
	-gen-asm-writer \
	-gen-emitter

.PHONY: all check-env verify-tblgen test qemu-smoke clean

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

clean:
	rm -rf build target
