##@ Codegen, Rustc & ISA Verification

.PHONY: verify-tblgen test-codegen test-rustc test-core test-link test-alloc test-abi test-fpu \
	test-opt-levels test-opt-size test-safety test-validation test-std test-std-cpp-interop \
	test-isa-ext test-rh850-isa test-tricore-isa test-qual-negative test-qkit \
	test-fls-validation test-clause12-audit test-compiletest test-compiletest-upstream \
	test-rust-fuzz test-rustlantis test-core-alloc test-abi-torture

RUSTC_ISOLATED = @mkdir -p $(1) && $(3) -o $(1)/$(notdir $(2)) && mv -f $(1)/$(notdir $(2)) $(2) && rm -rf $(1)

TBLGEN_OUTPUT_NAMES := $(patsubst -gen-%,%,$(TBLGEN_MODES)) disasm
TBLGEN_TRICORE_INCS := $(foreach m,$(TBLGEN_OUTPUT_NAMES),build/tblgen/TriCore/TriCoreGen$(m).inc)
TBLGEN_RH850_INCS := $(foreach m,$(TBLGEN_OUTPUT_NAMES),build/tblgen/RH850/RH850Gen$(m).inc)
TBLGEN_ALL_INCS := $(TBLGEN_TRICORE_INCS) $(TBLGEN_RH850_INCS)
TBLGEN_INTRINSICS_STAMP := build/tblgen/inc/.intrinsics.stamp
TBLGEN_TRICORE_SRCS := $(wildcard llvm-targets/TriCore/*.td)
TBLGEN_RH850_SRCS := $(wildcard llvm-targets/RH850/*.td)

$(TBLGEN_INTRINSICS_STAMP): $(wildcard patches/llvm-22-rustauto.patch $(LLVM_INC)/llvm/IR/Intrinsics.td) $(FORCE_PREREQ)
	@rm -rf build/tblgen/inc
	@mkdir -p build/tblgen/TriCore build/tblgen/RH850 build/tblgen/inc/llvm/include/llvm/IR
	@cp $(LLVM_INC)/llvm/IR/Intrinsics.td build/tblgen/inc/llvm/include/llvm/IR/Intrinsics.td
	@git apply --directory=build/tblgen/inc \
		--include='*llvm/include/llvm/IR/Intrinsics*.td' \
		patches/llvm-22-rustauto.patch
	@touch $@

$(TBLGEN_TRICORE_INCS): build/tblgen/TriCore/TriCoreGen%.inc: $(TBLGEN_INTRINSICS_STAMP) $(TBLGEN_TRICORE_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@set -e; mode="-gen-$(if $(filter disasm,$*),disassembler,$*)"; \
	echo "[llvm-tblgen TriCore] $$mode"; \
	$(LLVM_TBLGEN) $$mode -I llvm-targets/TriCore \
		-I build/tblgen/inc/llvm/include -I $(LLVM_INC) \
		llvm-targets/TriCore/TriCore.td -o $@; \
	test -s $@

$(TBLGEN_RH850_INCS): build/tblgen/RH850/RH850Gen%.inc: $(TBLGEN_INTRINSICS_STAMP) $(TBLGEN_RH850_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@set -e; mode="-gen-$(if $(filter disasm,$*),disassembler,$*)"; \
	echo "[llvm-tblgen RH850] $$mode"; \
	$(LLVM_TBLGEN) $$mode -I llvm-targets/RH850 \
		-I build/tblgen/inc/llvm/include -I $(LLVM_INC) \
		llvm-targets/RH850/RH850.td -o $@; \
	test -s $@

verify-tblgen: $(TBLGEN_ALL_INCS) ## Run llvm-tblgen checks for TriCore and RH850
	@echo "TableGen verification passed for TriCore and RH850."

test-codegen: ## Verify LLVM IR & Rust codegen via llc
	@test -x $(LLC) || (echo "ERROR: $(LLC) not built; run 'make build-llc' first." >&2; exit 1)
	@$(LLC) --version | grep -q "tricore" && $(LLC) --version | grep -q "rh850"
	@mkdir -p build/codegen
	@set -e; \
	for f in tricore_smoke tricore_phase1b tricore_bitfield_insert_extr; do \
		$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm tests/codegen/$$f.ll -o build/codegen/$$f.s; \
		$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/$$f.ll -o build/codegen/$$f.o; \
		readelf -h build/codegen/$$f.o | grep -q "Siemens Tricore"; \
	done; \
	for f in rh850_smoke rh850_phase1b; do \
		$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm tests/codegen/$$f.ll -o build/codegen/$$f.s; \
		$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/$$f.ll -o build/codegen/$$f.o; \
		readelf -h build/codegen/$$f.o | grep -q "Renesas V850 (using RH850 ABI)"; \
	done; \
	for f in basic_math phase1b_control_mem phase2a_core_ops; do \
		PATH="$(HOME)/.cargo/bin:$(PATH)" $(RUSTC) --emit=llvm-ir -O --crate-type=lib tests/codegen/$$f.rs -o build/codegen/$$f.ll; \
		grep -v '^target \(datalayout\|triple\)' build/codegen/$$f.ll > build/codegen/$$f.notarget.ll; \
		$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm build/codegen/$$f.notarget.ll -o build/codegen/$$f.tricore.s; \
		$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj build/codegen/$$f.notarget.ll -o build/codegen/$$f.tricore.o; \
		$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm build/codegen/$$f.notarget.ll -o build/codegen/$$f.rh850.s; \
		$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj build/codegen/$$f.notarget.ll -o build/codegen/$$f.rh850.o; \
		readelf -h build/codegen/$$f.tricore.o | grep -q "Siemens Tricore"; \
		readelf -h build/codegen/$$f.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"; \
	done
	@echo "Codegen tests passed for TriCore and RH850 (IR + Rust -> .s & .o)."

test-rustc: ## Verify direct stage-1 rustc compilation
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@set -e; for t in $(SYSROOT_TARGETS); do $(RUSTC_STAGE1) --print target-list | grep -q "^$$t$$"; done
	@mkdir -p build/rustc
	@set -e; for spec in bare_tricore_rh850:bare phase2a_rustc:phase2a; do \
		src="$${spec%%:*}"; pfx="$${spec#*:}"; \
		for pair in tricore-tc162-unknown-none-eabi:tricore rh850-g4mh-unknown-none-eabi:rh850; do \
			tgt="$${pair%%:*}"; tag="$${pair#*:}"; \
			exp=$$([ "$$tag" = tricore ] && echo 'Siemens Tricore' || echo 'Renesas V850 (using RH850 ABI)'); \
			$(RUSTC_STAGE1) --target $$tgt --emit=asm -O tests/rustc/$$src.rs -o build/rustc/$$pfx.$$tag.s; \
			$(RUSTC_STAGE1) --target $$tgt --emit=obj -O tests/rustc/$$src.rs -o build/rustc/$$pfx.$$tag.o; \
			readelf -h build/rustc/$$pfx.$$tag.o | grep -q "$$exp"; \
		done; \
	done
	@echo "Direct stage1 rustc tests passed for TriCore and RH850."

test-core: build-sysroot ## Verify core/compiler_builtins and #![no_std] builds
	@mkdir -p build/rustc
	@set -e; for pair in tricore-tc162-unknown-none-eabi:tricore rh850-g4mh-unknown-none-eabi:rh850; do \
		tgt="$${pair%%:*}"; tag="$${pair#*:}"; \
		exp=$$([ "$$tag" = tricore ] && echo 'Siemens Tricore' || echo 'Renesas V850 (using RH850 ABI)'); \
		for e in asm obj; do \
			ext=$$([ "$$e" = asm ] && echo s || echo o); \
			mkdir -p build/rustc/.cgu-core; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=$$e -O -L build/sysroot/$$tgt --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/.cgu-core/nostd_core_smoke.$$tag.$$ext; \
			mv -f build/rustc/.cgu-core/nostd_core_smoke.$$tag.$$ext build/rustc/nostd_core_smoke.$$tag.$$ext; \
			rm -rf build/rustc/.cgu-core; \
		done; \
		readelf -h build/sysroot/$$tgt/libcore.rlib 2>/dev/null | grep -q "$$exp"; \
		readelf -h build/sysroot/$$tgt/libcompiler_builtins.rlib 2>/dev/null | grep -q "$$exp"; \
		readelf -h build/rustc/nostd_core_smoke.$$tag.o | grep -q "$$exp"; \
	done
	@echo "Upstream core, compiler_builtins, and #![no_std] tests passed for TriCore and RH850."

test-link: build-sysroot $(STAGE1_RUST_LLD) build/bsp/tricore_start_qemu.o build/bsp/tricore_tc3xx_start.o build/bsp/rh850_start.o ## Verify LLD linking and DWARF for TriCore & RH850
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_smoke.elf
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/memory.x -C link-arg=build/bsp/tricore_tc3xx_start.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_tc3xx.elf
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) -g -O -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/rustc/rh850_exec_smoke.rs -o build/rustc/rh850_exec_smoke.elf
	readelf -h build/rustc/tricore_exec_smoke.elf | grep -q "EXEC (Executable file)" && readelf -h build/rustc/tricore_exec_smoke.elf | grep -q "Siemens Tricore"
	readelf -h build/rustc/tricore_exec_tc3xx.elf | grep -q "EXEC (Executable file)" && readelf -h build/rustc/tricore_exec_tc3xx.elf | grep -q "Siemens Tricore"
	readelf -h build/rustc/rh850_exec_smoke.elf | grep -q "EXEC (Executable file)" && readelf -h build/rustc/rh850_exec_smoke.elf | grep -q "Renesas V850 (using RH850 ABI)"
	readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " _start$$" && readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " rust_main$$"
	! readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " __muldi3$$"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/rustc/tricore_exec_smoke.elf | grep -q "mul\.u "
	readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " _start$$" && readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " rust_main$$"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_exec_smoke.elf | grep -q "mulu "
	@set -e; for e in tricore_exec_smoke.elf tricore_exec_tc3xx.elf rh850_exec_smoke.elf; do $(LLVM_DWARFDUMP) --verify build/rustc/$$e; done
	python3 scripts/run-qemu-check.py --arch rh850 --optional "build/rustc/rh850_exec_smoke.elf=108:RH850 exec smoke"
	@echo "LLD linking and DWARF verification passed for TriCore and RH850."

test-alloc: build-sysroot ## Verify alloc collections on TriCore and RH850
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD_ALLOC,tricore-tc162-unknown-none-eabi) --emit=obj -O tests/rustc/alloc_smoke.rs -o build/rustc/alloc_smoke.tricore.o
	readelf -h build/rustc/alloc_smoke.tricore.o | grep -q "Siemens Tricore"
	$(call RUSTC_NOSTD_ALLOC,rh850-g4mh-unknown-none-eabi) --emit=obj -O tests/rustc/alloc_smoke.rs -o build/rustc/alloc_smoke.rh850.o
	readelf -h build/rustc/alloc_smoke.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Upstream alloc smoke tests passed for TriCore and RH850."

test-abi: build-sysroot ## Verify calling convention and ABI register pairs
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=asm -O tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.tricore.s
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -O tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.tricore.o
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=asm -O tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.rh850.s
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -O tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.rh850.o
	@awk '/^tricore_abi_probe:/,/^\.Lfunc_end/' build/rustc/abi_vendor_interop.tricore.s > build/rustc/tricore_probe.txt
	$(call CHECK_DISASM,build/rustc/tricore_probe.txt,tricore_abi_probe,"a4" "a5" "d4" "d5" "d6" "d7" "a2")
	@awk '/^rh850_abi_probe:/,/^\.Lfunc_end/' build/rustc/abi_vendor_interop.rh850.s > build/rustc/rh850_probe.txt
	$(call CHECK_DISASM,build/rustc/rh850_probe.txt,rh850_abi_probe,"r6" "r8" "r9" "0\[r3\]" "4\[r3\]" "r10" "r11")
	@echo "Vendor ABI register-pair alignment tests passed for TriCore EABI and RH850 CC-RH."

test-fpu: test-link ## Verify FPU/DFPU codegen and execution
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=asm -O tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.tricore.s
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -O tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.tricore.o
	$(call CHECK_DISASM,build/rustc/fpu_smoke.tricore.s,tricore fpu,"add\.f" "sub\.f" "mul\.f" "div\.f" "cmp\.f" "itof" "ftoiz" "utof" "ftouz" "disable" "enable")
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=asm -O tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.rh850.s
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -O tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.rh850.o
	$(call CHECK_DISASM,build/rustc/fpu_smoke.rh850.s,rh850 fpu,"addf\.s" "subf\.s" "mulf\.s" "divf\.s" "cvtf\.ws" "trncf\.sw" "cvtf\.uws" "trncf\.suw" "cmpf\.s" "trfsr" "di" "ei")
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_fpu_exec.rs -o build/rustc/tricore_fpu_exec.elf
	readelf -h build/rustc/tricore_fpu_exec.elf | grep -q "EXEC (Executable file)" && readelf -h build/rustc/tricore_fpu_exec.elf | grep -q "Siemens Tricore"
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_fpu_exec.elf
	@echo "Hardware FPU (+fpu) and interrupt tests passed for TriCore and RH850."

OPT_MATRIX_LEVELS := 0 2 z
OPT_MATRIX_STAMPS := $(foreach t,$(SYSROOT_TARGETS),$(foreach o,$(OPT_MATRIX_LEVELS),build/rustc/opt_matrix/.opt_$(t)-O$(o).stamp))

define OPT_MATRIX_RULE
build/rustc/opt_matrix/.opt_$(1)-O$(2).stamp: build/sysroot/$(1)/libcore.rlib build/sysroot/$(1)/libcompiler_builtins.rlib $$(RUSTC_STAGE1) $$(wildcard tests/rustc/fpu_smoke.rs tests/rustc/nostd_core_smoke.rs) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	@echo "[opt-matrix] $(1) -C opt-level=$(2)"
	$$(call RUSTC_ISOLATED,build/rustc/opt_matrix/.cgu-$(1)-O$(2),build/rustc/opt_matrix/fpu_$(1)-O$(2).o,$$(RUSTC_STAGE1) --target $(1) --edition 2024 --emit=obj -C opt-level=$(2) --extern core=build/sysroot/$(1)/libcore.rlib --extern compiler_builtins=build/sysroot/$(1)/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs)
	$$(call CHECK_ELF_MACHINE,$(1),build/rustc/opt_matrix/fpu_$(1)-O$(2).o)
	$$(call RUSTC_ISOLATED,build/rustc/opt_matrix/.cgu-$(1)-O$(2),build/rustc/opt_matrix/core_$(1)-O$(2).o,$$(RUSTC_STAGE1) --target $(1) --edition 2024 --emit=obj -C opt-level=$(2) --extern core=build/sysroot/$(1)/libcore.rlib --extern compiler_builtins=build/sysroot/$(1)/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs)
	$$(call CHECK_ELF_MACHINE,$(1),build/rustc/opt_matrix/core_$(1)-O$(2).o)
	@touch $$@
endef
$(foreach t,$(SYSROOT_TARGETS),$(foreach o,$(OPT_MATRIX_LEVELS),$(eval $(call OPT_MATRIX_RULE,$(t),$(o)))))

test-opt-levels: build-sysroot $(OPT_MATRIX_STAMPS) ## Verify -O0/-O2/-Oz optimization matrix across all 6 targets
	@echo "Optimization matrix (-O0, -O2, -Oz) passed across all 6 targets."

test-opt-size: test-link test-fpu ## Verify code-size compression (-Oz) & scheduler output
	@mkdir -p build/rustc
	@set -e; for opt in 2 z; do \
		mkdir -p build/rustc/.cgu-opt-size; \
		$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -C opt-level=$$opt -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/.cgu-opt-size/tricore_exec_o$$opt.elf; \
		mv -f build/rustc/.cgu-opt-size/tricore_exec_o$$opt.elf build/rustc/tricore_exec_o$$opt.elf; \
		$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -C opt-level=$$opt tests/rustc/nostd_core_smoke.rs -o build/rustc/.cgu-opt-size/nostd_o$$opt.tricore.o; \
		mv -f build/rustc/.cgu-opt-size/nostd_o$$opt.tricore.o build/rustc/nostd_o$$opt.tricore.o; \
		$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -C opt-level=$$opt tests/rustc/nostd_core_smoke.rs -o build/rustc/.cgu-opt-size/nostd_o$$opt.rh850.o; \
		mv -f build/rustc/.cgu-opt-size/nostd_o$$opt.rh850.o build/rustc/nostd_o$$opt.rh850.o; \
		$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -C opt-level=$$opt tests/validation/val_coremark_bench.rs -o build/rustc/.cgu-opt-size/coremark_o$$opt.tricore.o; \
		mv -f build/rustc/.cgu-opt-size/coremark_o$$opt.tricore.o build/rustc/coremark_o$$opt.tricore.o; \
		$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -C opt-level=$$opt tests/validation/val_coremark_bench.rs -o build/rustc/.cgu-opt-size/coremark_o$$opt.rh850.o; \
		mv -f build/rustc/.cgu-opt-size/coremark_o$$opt.rh850.o build/rustc/coremark_o$$opt.rh850.o; \
		rm -rf build/rustc/.cgu-opt-size; \
	done
	readelf -h build/rustc/tricore_exec_oz.elf | grep -q "Siemens Tricore"
	python3 scripts/elf32_util.py check-size build/rustc/tricore_exec_oz.elf build/rustc/tricore_exec_o2.elf --max-small 576 --label "opt-size TriCore exec"
	python3 scripts/elf32_util.py check-size build/rustc/coremark_oz.tricore.o build/rustc/coremark_o2.tricore.o --max-small 1100 --label "opt-size TriCore CoreMark"
	python3 scripts/elf32_util.py check-size build/rustc/coremark_oz.rh850.o build/rustc/coremark_o2.rh850.o --max-small 960 --label "opt-size RH850 CoreMark"
	python3 scripts/elf32_util.py check-size build/rustc/nostd_oz.tricore.o build/rustc/nostd_o2.tricore.o --max-small 176 --label "opt-size TriCore nostd budget"
	python3 scripts/elf32_util.py check-size build/rustc/nostd_oz.rh850.o build/rustc/nostd_o2.rh850.o --max-small 152 --label "opt-size RH850 nostd budget"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/fpu_smoke.rh850.o > build/rustc/fpu_smoke.rh850.dis
	$(call CHECK_DISASM,build/rustc/fpu_smoke.rh850.dis,rh850 fpu_smoke,"cmpf\.s" "trfsr" "trncf\.suw" "cvtf\.uws")
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_exec_smoke.elf > build/rustc/rh850_exec_smoke.dis
	$(call CHECK_DISASM,build/rustc/rh850_exec_smoke.dis,rh850_exec_smoke,"prepare" "dispose")
	printf "\tsld.w 8[ep], r6\n\tsst.w r6, 8[ep]\n" | $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj - -o build/rustc/rh850_short_ep.o
	$(call RUSTC_ISOLATED,build/rustc/.cgu-opt-size,build/rustc/fpu_tc18_sched.o,$(call RUSTC_NOSTD,tricore-tc18-unknown-none-eabi) --emit=obj -O tests/rustc/fpu_smoke.rs)
	$(call RUSTC_ISOLATED,build/rustc/.cgu-opt-size,build/rustc/fpu_g4mh_sched.o,$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -O tests/rustc/fpu_smoke.rs)
	@echo "Code-size compression (-Oz), RH850 prepare/dispose + FPU, and dual-issue scheduler tests passed."

test-safety: check-specs test-link ## Verify safety gates (.stack_sizes, repro, DWARF)
	@mkdir -p build/rustc
	$(call RUSTC_ISOLATED,build/rustc/.cgu-safety,build/rustc/tricore_stack.o,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -O -Z emit-stack-sizes tests/rustc/tricore_exec_smoke.rs)
	readelf -S build/rustc/tricore_stack.o | grep -q "\.stack_sizes"
	$(call RUSTC_ISOLATED,build/rustc/.cgu-safety,build/rustc/rh850_stack.o,$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -O -Z emit-stack-sizes tests/rustc/rh850_exec_smoke.rs)
	readelf -S build/rustc/rh850_stack.o | grep -q "\.stack_sizes"
	@set -e; for pair in tricore-tc162-unknown-none-eabi:tricore rh850-g4mh-unknown-none-eabi:rh850; do \
		tgt="$${pair%%:*}"; tag="$${pair#*:}"; \
		for n in 1 2; do \
			mkdir -p build/rustc/.cgu-safety; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -O --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/.cgu-safety/repro$$n.$$tag.o; \
			mv -f build/rustc/.cgu-safety/repro$$n.$$tag.o build/rustc/repro$$n.$$tag.o; \
			rm -rf build/rustc/.cgu-safety; \
		done; \
		cmp -s build/rustc/repro1.$$tag.o build/rustc/repro2.$$tag.o; \
		readelf -s build/rustc/$${tag}_exec_smoke.elf | grep -q " _start$$"; \
		readelf -s build/rustc/$${tag}_exec_smoke.elf | grep -q " rust_main$$"; \
		$(LLVM_DWARFDUMP) --name=rust_main build/rustc/$${tag}_exec_smoke.elf 2>/dev/null | grep -q "DW_AT_decl_line"; \
	done
	@echo "Safety gates (.stack_sizes, bit-identical reproducibility, DWARF line info) passed."

VAL_SEM_SHA256S := $(foreach t,$(SYSROOT_TARGETS),$(foreach o,0 2 z,build/validation/val_sem_$(t)_O$(o).sha256))
VAL_COREMARK_O2_OBJS := $(foreach t,$(SYSROOT_TARGETS),build/validation/val_coremark_$(t)_O2.o)
VAL_COREMARK_OZ_OBJS := $(foreach t,$(SYSROOT_TARGETS),build/validation/val_coremark_$(t)_Oz.o)
VAL_COREMARK_OBJS := $(VAL_COREMARK_O2_OBJS) $(VAL_COREMARK_OZ_OBJS)
VAL_SEM_ELFS := $(foreach o,0 2 z,build/validation/val_core_semantics_O$(o).elf)
VAL_COREMARK_ELFS := $(foreach o,2 z,build/validation/val_coremark_O$(o).elf)

build/validation/.val_atomics_tricore.stamp: build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib $(STAGE1_RUST_LLD) build/bsp/tricore_start_qemu.o $(RUSTC_STAGE1) $(wildcard tests/validation/val_atomics.rs bsp/tricore-tc3xx/qemu-testboard.x) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-tricore,build/validation/val_atomics.tricore.s,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=asm -O tests/validation/val_atomics.rs)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-tricore,build/validation/val_atomics.tricore.o,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) --emit=obj -O tests/validation/val_atomics.rs)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-tricore,build/validation/val_atomics.elf,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_atomics.rs)
	$(call CHECK_DISASM,build/validation/val_atomics.tricore.s,tricore atomics,"cmpswap\.w" "swap\.w" "dsync")
	! grep -qE "__(atomic|sync)_" build/validation/val_atomics.tricore.s
	printf "\tswap.w [a4]0, d2\n\tcmpswap.w [a4]0, e2\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o build/validation/tricore_atomic_mc.o
	$(LLVM_DWARFDUMP) --verify build/validation/val_atomics.elf
	@touch $@

build/validation/.val_atomics_rh850.stamp: build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib $(STAGE1_RUST_LLD) build/bsp/rh850_start.o $(RUSTC_STAGE1) $(wildcard tests/validation/val_atomics.rs bsp/rh850-u2x/memory.x) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-rh850,build/validation/val_atomics.rh850.s,$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=asm -O tests/validation/val_atomics.rs)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-rh850,build/validation/val_atomics.rh850.o,$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) --emit=obj -O tests/validation/val_atomics.rs)
	$(call RUSTC_ISOLATED,build/validation/.cgu-atomics-rh850,build/validation/val_atomics.rh850.elf,$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) -g -O -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/validation/val_atomics.rs)
	$(call CHECK_DISASM,build/validation/val_atomics.rh850.s,rh850 atomics,"ldl\.w" "stc\.w" "ldl\.bu" "stc\.b" "ldl\.hu" "stc\.h" "cll" "syncm")
	! grep -qE "__(atomic|sync)_" build/validation/val_atomics.rh850.s
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/validation/val_atomics.rh850.elf > build/validation/val_atomics.rh850.dis
	$(call CHECK_DISASM,build/validation/val_atomics.rh850.dis,rh850 atomics elf,"ldl\.w" "stc\.w")
	$(LLVM_DWARFDUMP) --verify build/validation/val_atomics.rh850.elf
	@touch $@

define VAL_SEM_REPRO_RULE
build/validation/val_sem_$(1)_O$(2).sha256: build/sysroot/$(1)/libcore.rlib build/sysroot/$(1)/libcompiler_builtins.rlib $$(RUSTC_STAGE1) $$(wildcard tests/validation/val_core_semantics.rs) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	@echo "[validation-semantics] $(1) -C opt-level=$(2)"
	$$(call RUSTC_ISOLATED,build/validation/.cgu-sem-$(1)-O$(2),build/validation/val_sem_$(1)_O$(2)_a.o,$$(RUSTC_STAGE1) --target $(1) --edition 2024 --emit=obj -C opt-level=$(2) --remap-path-prefix=$$$$(pwd)=/src --extern core=build/sysroot/$(1)/libcore.rlib --extern compiler_builtins=build/sysroot/$(1)/libcompiler_builtins.rlib tests/validation/val_core_semantics.rs)
	$$(call RUSTC_ISOLATED,build/validation/.cgu-sem-$(1)-O$(2),build/validation/val_sem_$(1)_O$(2)_b.o,$$(RUSTC_STAGE1) --target $(1) --edition 2024 --emit=obj -C opt-level=$(2) --remap-path-prefix=$$$$(pwd)=/src --extern core=build/sysroot/$(1)/libcore.rlib --extern compiler_builtins=build/sysroot/$(1)/libcompiler_builtins.rlib tests/validation/val_core_semantics.rs)
	cmp -s build/validation/val_sem_$(1)_O$(2)_a.o build/validation/val_sem_$(1)_O$(2)_b.o
	(cd build/validation && sha256sum "val_sem_$(1)_O$(2)_a.o" > "val_sem_$(1)_O$(2).sha256")
endef
$(foreach t,$(SYSROOT_TARGETS),$(foreach o,0 2 z,$(eval $(call VAL_SEM_REPRO_RULE,$(t),$(o)))))

build/validation/reproducibility.sha256: $(VAL_SEM_SHA256S)
	@mkdir -p $(@D)
	cat $(VAL_SEM_SHA256S) > $@

$(VAL_COREMARK_O2_OBJS): build/validation/val_coremark_%_O2.o: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(wildcard tests/validation/val_coremark_bench.rs) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-cm-$*-O2,$@,$(RUSTC_STAGE1) --target $* --edition 2024 --emit=obj -C opt-level=2 --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib tests/validation/val_coremark_bench.rs)

$(VAL_COREMARK_OZ_OBJS): build/validation/val_coremark_%_Oz.o: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(wildcard tests/validation/val_coremark_bench.rs) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-cm-$*-Oz,$@,$(RUSTC_STAGE1) --target $* --edition 2024 --emit=obj -C opt-level=z --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib tests/validation/val_coremark_bench.rs)

$(VAL_SEM_ELFS): build/validation/val_core_semantics_O%.elf: build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib $(STAGE1_RUST_LLD) build/bsp/tricore_start_qemu.o $(RUSTC_STAGE1) $(wildcard tests/validation/val_core_semantics.rs bsp/tricore-tc3xx/qemu-testboard.x) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-sem-elf-O$*,$@,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -C opt-level=$* -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_core_semantics.rs)
	$(LLVM_DWARFDUMP) --verify $@

$(VAL_COREMARK_ELFS): build/validation/val_coremark_O%.elf: build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib $(STAGE1_RUST_LLD) build/bsp/tricore_start_qemu.o $(RUSTC_STAGE1) $(wildcard tests/validation/val_coremark_bench.rs bsp/tricore-tc3xx/qemu-testboard.x) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_ISOLATED,build/validation/.cgu-cm-elf-O$*,$@,$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -C opt-level=$* -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_coremark_bench.rs)

test-validation: test-link build/validation/.val_atomics_tricore.stamp build/validation/.val_atomics_rh850.stamp build/validation/reproducibility.sha256 $(VAL_COREMARK_OBJS) $(VAL_SEM_ELFS) $(VAL_COREMARK_ELFS) ## Verify native atomics, semantics matrix, CoreMark, and SHA-256 repro
	python3 scripts/elf32_util.py check-size --label coremark-flash \
		$(foreach t,$(SYSROOT_TARGETS),--report $(t):build/validation/val_coremark_$(t)_Oz.o:build/validation/val_coremark_$(t)_O2.o)
	@echo "Validation suite (native atomics, core semantics matrix, CoreMark kernel, SHA-256 repro) passed."

test-std: install-toolchain ## Verify Rust std + panic=unwind across all 4 targets
	@mkdir -p build/rustc-std
	$(RUSTC) --edition 2024 -O tests/rustc/std_unwind_test.rs -o build/rustc-std/host_std
	$(call RUSTC_TC,tricore-tc162-unknown-rustauto-eabi) -O -g -C panic=abort $(STD_LINK_ARGS) tests/rustc/std_unwind_test.rs -o build/rustc-std/std_abort_tc162.elf
	@set -e; for spec in $(STD_TARGET_SPECS); do \
		tgt="$${spec%%:*}"; rest="$${spec#*:}"; mach="$${rest%%:*}"; ef="$${rest#*:}"; \
		tag=$$(echo "$$tgt" | sed 's/tricore-tc/tc/; s/-unknown-rustauto-eabi//; s/rh850-/rh850/'); \
		elf="build/rustc-std/std_unwind_$$tag.elf"; \
		$(TOOLCHAIN_BIN)/rustc --target $$tgt --edition 2024 -O -g $(STD_LINK_ARGS) tests/rustc/std_unwind_test.rs -o "$$elf"; \
		readelf -h "$$elf" | grep -q "$$mach" && readelf -h "$$elf" | grep -q "$$ef"; \
		readelf -S "$$elf" | grep -q "\.eh_frame" && readelf -S "$$elf" | grep -q "\.eh_frame_hdr" && readelf -S "$$elf" | grep -q "\.gcc_except_table"; \
		$(LLVM_NM) "$$elf" | grep -q "rust_eh_personality" && $(LLVM_NM) "$$elf" | grep -q "_Unwind_RaiseException" && $(LLVM_NM) "$$elf" | grep -q "_Unwind_Resume"; \
		$(LLVM_DWARFDUMP) --verify "$$elf"; \
		echo "[std ELF+DWARF OK] std_unwind_$$tag.elf ($$ef)"; \
	done
	$(LLVM_DWARFDUMP) --verify build/rustc-std/std_abort_tc162.elf
	python3 scripts/run-qemu-check.py \
		"build/rustc-std/std_unwind_tc162.elf=@exit:build/rustc-std/host_std:Target std (panic=unwind)" \
		"build/rustc-std/std_abort_tc162.elf=@exit:build/rustc-std/host_std:Target std (panic=abort)"
	@echo "Target std & Rust panic=unwind verification passed across all 4 targets."

test-std-cpp-interop: install-toolchain ## Verify Rust std + C++17 cross-language unwinding
	@mkdir -p build/rustc-std
	@set -e; for spec in \
		"tricore-unknown-none-eabi:tc37x:tricore-tc162-unknown-rustauto-eabi:tricore/tc162:tc162" \
		"tricore-unknown-none-eabi:tc49x:tricore-tc18-unknown-rustauto-eabi:tricore/tc18:tc18" \
		"rh850-unknown-none-eabi:rh850g4mh:rh850-g4mh-unknown-rustauto-eabi:rh850/g4mh:g4mh"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		c_tgt="$$1"; cpu="$$2"; r_tgt="$$3"; rt_sub="$$4"; tag="$$5"; \
		$(TOOLCHAIN_BIN)/clang++ --target=$$c_tgt -mcpu=$$cpu -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -c tests/rustc/std_cpp_unwind_helper.cpp -o build/rustc-std/std_cpp_unwind_helper_$$tag.o; \
		$(TOOLCHAIN_BIN)/rustc --target $$r_tgt --edition 2024 -O -g -C panic=unwind -C link-arg=build/rustc-std/std_cpp_unwind_helper_$$tag.o -C link-arg=-Lbuild/toolchain/lib/clang-runtimes/$$rt_sub/lib -C link-arg=-lc++ $(STD_LINK_ARGS) tests/rustc/std_cpp_unwind_test.rs -o build/rustc-std/std_cpp_unwind_$$tag.elf; \
		$(LLVM_NM) build/rustc-std/std_cpp_unwind_$$tag.elf | grep -q "rust_eh_personality"; \
		$(LLVM_NM) build/rustc-std/std_cpp_unwind_$$tag.elf | grep -q "__gxx_personality_v0"; \
		$(LLVM_DWARFDUMP) --verify build/rustc-std/std_cpp_unwind_$$tag.elf; \
	done
	python3 scripts/run-qemu-check.py "build/rustc-std/std_cpp_unwind_tc162.elf=91:Rust std + C++17 cross-language unwind"

test-isa-ext: test-link build-atomic64 build/bsp/rh850_start_ram.o ## Verify extended ISA (div/divu/divq/fma/sqrt + atomic64)
	@mkdir -p build/validation
	$(call RUSTC_NOSTD_HAL,tricore-tc162-unknown-none-eabi,rustauto_atomic64) --emit=asm -O tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.tricore.s
	$(call RUSTC_NOSTD_HAL,tricore-tc162-unknown-none-eabi,rustauto_atomic64) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.elf
	$(call CHECK_DISASM,build/validation/val_isa_ext.tricore.s,tricore isa_ext,"div " "div\.u " "madd\.f")
	! grep -qE "__(div|mod|udiv|umod)si3" build/validation/val_isa_ext.tricore.s
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_atomic64) --emit=asm -O tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.rh850.s
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_atomic64) -g -O -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.rh850.elf
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_atomic64) -g -O -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.rh850_ram.elf
	python3 scripts/elf32_util.py check-symbol build/validation/val_isa_ext.rh850.elf --pattern "rustauto_atomic64.*LOCKS" --range 0xFE000000:0xFE060000 --section .shared_bss --machine 36
	python3 scripts/elf32_util.py check-symbol build/validation/val_isa_ext.rh850_ram.elf --pattern "rustauto_atomic64.*LOCKS" --range 0xFE000000:0xFE040000 --section .shared_bss --machine 36
	python3 scripts/elf32_util.py check-ram build/validation/val_isa_ext.rh850_ram.elf --profile u2b24e
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/validation/val_isa_ext.rh850.elf > build/validation/val_isa_ext.rh850.dis
	$(call CHECK_DISASM,build/validation/val_isa_ext.rh850.s,rh850 isa_ext.s,"divq[[:space:]]" "divqu[[:space:]]" "absf\.s" "negf\.s" "sqrtf\.s" "fmaf\.s")
	$(call CHECK_DISASM,build/validation/val_isa_ext.rh850.dis,rh850 isa_ext.elf,"divq[[:space:]]" "divqu[[:space:]]" "absf\.s" "negf\.s" "sqrtf\.s" "fmaf\.s")
	! grep -qE "__(div|mod|udiv|umod)si3" build/validation/val_isa_ext.rh850.s
	$(LLVM_DWARFDUMP) --verify build/validation/val_isa_ext.elf && $(LLVM_DWARFDUMP) --verify build/validation/val_isa_ext.rh850.elf && $(LLVM_DWARFDUMP) --verify build/validation/val_isa_ext.rh850_ram.elf
	@echo "Extended ISA (div/divu/divq/fma/sqrt/abs/neg + atomic64 shim) passed for TriCore and RH850."

test-rh850-isa: install-toolchain test-link build-rh850-hal build/bsp/rh850_start.o build/bsp/rh850_start_ram.o ## Verify RH850 G3M/G4MH/FXU/SIMD ISA, HAL & thunks
	LLVM_MC="$(LLVM_MC)" LLD="$(LLD)" LLC="$(LLC)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" \
		LLVM_DWARFDUMP="$(LLVM_DWARFDUMP)" RUSTC_STAGE1="$(RUSTC_STAGE1)" \
		python3 scripts/test-isa.py --arch rh850
	$(MAKE) build-u2b24e-hil-c build-u2b24e-hil-std

test-tricore-isa: install-toolchain test-link build-tricore-hal build/bsp/tricore_tc4xx_start.o build/bsp/tricore_tc4xx_start_ram.o build/bsp/tricore_tc3xx_start.o build/bsp/tricore_start_qemu.o ## Verify TriCore TC1.6.2/TC1.8/HV ISA, HAL & thunks
	LLVM_MC="$(LLVM_MC)" LLD="$(LLD)" LLC="$(LLC)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" \
		LLVM_DWARFDUMP="$(LLVM_DWARFDUMP)" RUSTC_STAGE1="$(RUSTC_STAGE1)" \
		python3 scripts/test-isa.py --arch tricore
	@$(MAKE) build-tc4d9-hil build-tc4d9-hil-ext build-tc4d9-hil-hv build-tc4d9-hil-c build-tc4d9-hil-smp build-tc4d9-hil-std build-tc4d9-hil-std-smp

test-qual-negative: install-toolchain ## Run fail-closed ISO 26262-8 negative qualification suite
	python3 scripts/test-qualification-negative.py $(QUAL_JOBS_FLAG)

test-fls-validation: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/tricore_tc4xx_start_ram.o ## Run FLS-mapped #![no_std] Rust validation suite on QEMU tc37x
	python3 scripts/test-fls-validation.py $(QUAL_JOBS_FLAG) --json build/validation/fls_validation_report.json

test-clause12-audit: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/tricore_tc4xx_start_ram.o ## Run ISO 26262-8 Clause 12 compiler_builtins audit
	python3 scripts/audit-target-libs.py $(QUAL_JOBS_FLAG) --json build/clause12/clause12_audit.json --md build/clause12/clause12_audit.md

test-compiletest: install-toolchain build/bsp/tricore_start_qemu.o ## Run RustAuto rustc compiletest suite (UI, LLVM IR/ASM FileCheck, QEMU run-pass)
	python3 scripts/run-compiletest.py $(QUAL_JOBS_FLAG) --json build/validation/compiletest_report.json

test-compiletest-upstream: ## Run curated upstream rustc x.py compiletest subset against stage-1 rustc (requires upstream/rust)
	python3 scripts/run-compiletest.py --upstream curated

test-rust-fuzz: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/tricore_tc4xx_start_ram.o build/bsp/rh850_start.o ## Run deterministic UB-free #![no_std] Rust differential fuzzer on QEMU tc37x + TC1.8/RH850 ELF
	python3 scripts/rust-fuzz-qemu.py $(QUAL_WORKERS_FLAG) --count $(RUST_FUZZ_COUNT) --seed $(RUST_FUZZ_SEED) --json build/validation/rust_fuzz_report.json

test-rustlantis: install-toolchain ## Run external Rustlantis MIR differential fuzzer on TriCore std QEMU (requires RUSTLANTIS_BIN)
	@test -n "$(RUSTLANTIS_BIN)" || (echo "ERROR: set RUSTLANTIS_BIN=/path/to/rustlantis-generate" >&2; exit 2)
	python3 scripts/rust-fuzz-qemu.py $(QUAL_WORKERS_FLAG) --rustlantis-bin "$(RUSTLANTIS_BIN)" --count $(RUST_FUZZ_COUNT) --seed $(RUST_FUZZ_SEED) --json build/validation/rustlantis_report.json

test-core-alloc: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/tricore_tc4xx_start_ram.o build/bsp/rh850_start.o ## Run custom #![no_std] test harness and core/alloc suite on QEMU tc37x + TC1.8/RH850 ELF
	python3 scripts/test-core-alloc.py $(QUAL_JOBS_FLAG) --json build/validation/core_alloc_report.json

test-abi-torture: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/tricore_tc4xx_start_ram.o build/bsp/rh850_start.o ## Run differential bidirectional ABI & C-interop torture suite on QEMU tc37x + TC1.8/RH850 EABI/CC-RH ELF
	python3 scripts/test-abi-torture.py $(QUAL_JOBS_FLAG) --json build/validation/abi_torture_report.json

test-qkit: install-toolchain ## Run Customer Qualification Kit (QKit) and generate TQR report
	python3 scripts/run-qkit.py $(QUAL_JOBS_FLAG) --prefix build/toolchain --out-dir build/qkit
	python3 scripts/verify-traceability.py --tqr build/qkit/TQR.json
