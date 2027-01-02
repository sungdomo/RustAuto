##@ Compiler, Sysroot & Toolchain Builds

.PHONY: build-llvm build-rustc bootstrap-compiler build-llc build-sysroot build-std-sysroot \
	build-atomic64 build-rh850-hal build-tricore-hal build-c-runtime build-safety-tools install-toolchain

build-llvm: ## Build out-of-tree LLVM 22 backends, clang, lld, and tools
	bash scripts/build-llvm.sh

build-rustc: ## Build stage-1 rustc compiler against build/llvm-rustc
	bash scripts/build-rustc.sh

bootstrap-compiler: build-llvm build-rustc ## Build LLVM 22 and stage-1 rustc
	@echo "Bootstrap complete. Next step: make install-toolchain"

build-llc: ## Configure and build out-of-tree llc (TriCore + RH850)
	@if [ ! -f build/llvm/CMakeCache.txt ]; then \
		cmake -S upstream/llvm-project/llvm -B build/llvm \
			-DCMAKE_BUILD_TYPE=Release \
			-DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ \
			-DLLVM_USE_LINKER=lld \
			-DLLVM_TARGETS_TO_BUILD="" \
			-DLLVM_EXPERIMENTAL_TARGETS_TO_BUILD="TriCore;RH850" \
			-DLLVM_ENABLE_PROJECTS="" \
			-DLLVM_INCLUDE_TESTS=OFF -DLLVM_INCLUDE_BENCHMARKS=OFF -DLLVM_INCLUDE_EXAMPLES=OFF; \
	fi
	cmake --build build/llvm --target llc -j$$(nproc)

$(SYSROOT_CORE_RLIBS): build/sysroot/%/libcore.rlib: $(RUSTC_STAGE1) $(RUST_CORE_SRCS) $(FORCE_PREREQ)
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@mkdir -p $(@D)
	@echo "[sysroot] Building core for $*"
	$(RUSTC_STAGE1) --target $* --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o $@
	$(call CHECK_ELF_MACHINE,$*,$@)

$(SYSROOT_CB_RLIBS): build/sysroot/%/libcompiler_builtins.rlib: build/sysroot/%/libcore.rlib $(RUSTC_STAGE1) $(RUST_COMPILER_BUILTINS_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building compiler_builtins for $*"
	$(RUSTC_STAGE1) --target $* --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/$*/libcore.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o $@
	$(call CHECK_ELF_MACHINE,$*,$@)

$(SYSROOT_ALLOC_RLIBS): build/sysroot/%/liballoc.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(RUST_ALLOC_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building alloc for $*"
	$(call RUSTC_NOSTD,$*) --crate-name alloc --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/alloc/src/lib.rs -o $@
	$(call CHECK_ELF_MACHINE,$*,$@)

$(SYSROOT_PROF_RLIBS): build/sysroot/%/libprofiler_builtins.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(PROFILER_BUILTINS_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building profiler_builtins for $*"
	$(call RUSTC_NOSTD,$*) --crate-name profiler_builtins --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked crates/rustauto-profiler-builtins/src/lib.rs -o $@

$(STAMP_DIR)/sysroot.stamp: $(SYSROOT_RLIBS)
	@mkdir -p $(@D)
	@touch $@
	@echo "Sysroot build (core, compiler_builtins, alloc) passed for all 6 targets."

build-sysroot: $(STAMP_DIR)/sysroot.stamp $(STAGE1_RUST_LLD) ## Build no_std core/compiler_builtins/alloc sysroots

build-std-sysroot: ## Build std sysroots for host and rustauto-eabi targets
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	cd upstream/rust && CARGO_INCREMENTAL="$${CARGO_INCREMENTAL:-0}" BOOTSTRAP_SKIP_TARGET_SANITY=1 python3 x.py build --stage 1 library/std library/proc_macro \
		--target x86_64-unknown-linux-gnu,tricore-tc162-unknown-rustauto-eabi,tricore-tc18-unknown-rustauto-eabi,rh850-g3m-unknown-rustauto-eabi,rh850-g4mh-unknown-rustauto-eabi \
		--warnings=warn --set rust.backtrace=false --set rust.debuginfo-level-std=0 --set build.optimized-compiler-builtins=false
	@echo "Host + target std/proc_macro/panic_unwind sysroots built for x86_64 and all 4 *-unknown-rustauto-eabi targets."

$(ATOMIC64_RLIBS): build/sysroot/%/librustauto_atomic64.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(ATOMIC64_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_NOSTD,$*) --crate-name rustauto_atomic64 --crate-type rlib -O crates/rustauto-atomic64/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/atomic64.stamp: $(ATOMIC64_RLIBS)
	@mkdir -p $(@D) && touch $@ && echo "64-bit atomic runtime shim built for all 6 targets."

build-atomic64: $(STAMP_DIR)/atomic64.stamp ## Build rustauto-atomic64 runtime libraries

$(RH850_HAL_RLIBS): build/sysroot/%/librustauto_rh850.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(RH850_HAL_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_NOSTD,$*) --crate-name rustauto_rh850 --crate-type rlib -O crates/rustauto-rh850/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/rh850-hal.stamp: $(RH850_HAL_RLIBS)
	@mkdir -p $(@D) && touch $@ && echo "RH850 HAL crate (rustauto_rh850) built for all RH850 targets."

build-rh850-hal: $(STAMP_DIR)/rh850-hal.stamp ## Build RH850 HAL crate into sysroots

$(TRICORE_HAL_RLIBS): build/sysroot/%/librustauto_tricore.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(TRICORE_HAL_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(call RUSTC_NOSTD,$*) --crate-name rustauto_tricore --crate-type rlib -O crates/rustauto-tricore/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/tricore-hal.stamp: $(TRICORE_HAL_RLIBS)
	@mkdir -p $(@D) && touch $@ && echo "TriCore HAL crate (rustauto_tricore) built for all TriCore targets."

build-tricore-hal: $(STAMP_DIR)/tricore-hal.stamp ## Build TriCore HAL crate into sysroots

$(STAMP_DIR)/c-runtime.stamp: scripts/build-c-runtime.py scripts/cli_util.py $(C_RUNTIME_SRCS) $(COMPILER_RT_SRCS) $(C_RUNTIME_TOOLS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	python3 scripts/build-c-runtime.py $(C_RUNTIME_BUILD_FLAGS)
	@touch $@

build-c-runtime: $(STAMP_DIR)/c-runtime.stamp ## Build freestanding C/C++ runtimes

SAFETY_TOOLS_RUSTC_WRAPPER ?= $(shell command -v sccache 2>/dev/null)

$(STAMP_DIR)/safety-tools.stamp: $(SAFETY_TOOLS_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(if $(strip $(SAFETY_TOOLS_RUSTC_WRAPPER)),RUSTC_WRAPPER="$(strip $(SAFETY_TOOLS_RUSTC_WRAPPER))" )PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) build --offline --release \
		-p rustauto-targets -p rustauto-stack-analyzer -p cargo-rustauto-cov -p cargo-rustauto-new -p rustauto-qemu-runner -p rustauto-image -p rustauto-size -p rustauto-prof -p rustauto-a2l
	@touch $@

build-safety-tools: $(STAMP_DIR)/safety-tools.stamp ## Build release host safety, self-test, stack-analysis, runner, and MC/DC coverage CLIs

INSTALL_TOOLCHAIN_ASSETS := \
	scripts/install-toolchain.sh \
	scripts/generate-sbom.py \
	scripts/lsl-to-ld.py \
	scripts/rlink-to-ld.py \
	scripts/cargo-stack-check.sh \
	scripts/verify-tricore-flash-elf.py \
	scripts/clang-tidy-report.py \
	scripts/clippy-report.py \
	scripts/run-qkit.py \
	scripts/verify-traceability.py \
	scripts/test-fls-validation.py \
	scripts/test-core-alloc.py \
	scripts/audit-target-libs.py \
	scripts/elf32_util.py \
	scripts/cli_util.py \
	scripts/qemu_util.py \
	scripts/rustauto_tools/__init__.py \
	scripts/rustauto_tools/compliance.py \
	tests/validation/val_fls_suite.rs \
	tests/validation/val_fls_panic_abort.rs \
	tests/validation/val_fls_stack_canary.rs \
	tests/validation/val_compiler_builtins.rs \
	tests/validation/val_core_alloc_suite.rs \
	tests/validation/nostd_test_harness.rs \
	$(shell find bsp cmake qualification crates/rustauto-cc crates/rustauto-bmhd crates/rustauto-profile crates/rustauto-tricore crates/rustauto-rh850 -type f 2>/dev/null | LC_ALL=C sort)

$(STAMP_DIR)/install-toolchain.stamp: $(STAMP_DIR)/safety-tools.stamp $(ALL_SYSROOT_RLIBS) $(STAMP_DIR)/c-runtime.stamp $(RUSTC_STAGE1) $(STD_SYSROOT_RLIBS) $(INSTALL_TOOLCHAIN_ASSETS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	bash scripts/install-toolchain.sh
	@touch $@

install-toolchain: $(STAMP_DIR)/install-toolchain.stamp ## Assemble self-contained toolchain in build/toolchain
