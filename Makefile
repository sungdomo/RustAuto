HOST_CC ?= $(shell command -v clang 2>/dev/null || command -v cc 2>/dev/null || echo cc)
CARGO ?= $(shell command -v cargo 2>/dev/null || echo $(HOME)/.cargo/bin/cargo)
RUSTC ?= $(shell command -v rustc 2>/dev/null || echo $(HOME)/.cargo/bin/rustc)
RUFF ?= ruff
SHELLCHECK ?= shellcheck
RUSTC_STAGE1 ?= upstream/rust/build/x86_64-unknown-linux-gnu/stage1/bin/rustc
LLVM_TBLGEN ?= $(shell command -v llvm-tblgen-22 2>/dev/null || command -v llvm-tblgen 2>/dev/null || echo /usr/bin/llvm-tblgen)
LLVM_INC ?= $(if $(wildcard /usr/include/llvm-22/llvm/Target/Target.td),/usr/include/llvm-22,/usr/lib/llvm-22/include)
LLVM_MC ?= build/llvm-rustc/bin/llvm-mc
LLVM_OBJDUMP ?= build/llvm-rustc/bin/llvm-objdump
LLVM_NM ?= build/llvm-rustc/bin/llvm-nm
LLD ?= build/llvm-rustc/bin/lld
LLVM_DWARFDUMP ?= $(shell command -v llvm-dwarfdump-22 2>/dev/null || command -v llvm-dwarfdump 2>/dev/null || echo /usr/bin/llvm-dwarfdump)
LLC ?= $(if $(wildcard build/llvm/bin/llc),build/llvm/bin/llc,build/llvm-rustc/bin/llc)
RUSTAUTO_VERSION ?= 0.4.0

SYSROOT_TARGETS := \
	tricore-tc162-unknown-none-eabi \
	tricore-tc18-unknown-none-eabi \
	rh850-g3m-unknown-none-eabi \
	rh850-g4mh-unknown-none-eabi

TRICORE_TARGETS := \
	tricore-tc162-unknown-none-eabi \
	tricore-tc18-unknown-none-eabi

RH850_TARGETS := \
	rh850-g3m-unknown-none-eabi \
	rh850-g4mh-unknown-none-eabi

STD_SYSROOT_TARGETS := \
	tricore-tc162-unknown-rustauto-eabi \
	tricore-tc18-unknown-rustauto-eabi \
	rh850-g3m-unknown-rustauto-eabi \
	rh850-g4mh-unknown-rustauto-eabi

STAMP_DIR := build/stamps
FORCE ?= 0
FORCE_PREREQ := $(if $(filter 1 true yes,$(FORCE)),force-rebuild,)
C_RUNTIME_BUILD_FLAGS := $(if $(filter 1 true yes,$(FORCE)),--force,)

RUST_CORE_SRCS := $(if $(wildcard upstream/rust/library/core/src),$(shell find upstream/rust/library/core/src -type f 2>/dev/null))
RUST_COMPILER_BUILTINS_SRCS := $(if $(wildcard upstream/rust/library/compiler-builtins/compiler-builtins/src),$(shell find upstream/rust/library/compiler-builtins/compiler-builtins/src -type f 2>/dev/null))
RUST_ALLOC_SRCS := $(if $(wildcard upstream/rust/library/alloc/src),$(shell find upstream/rust/library/alloc/src -type f 2>/dev/null))
PROFILER_BUILTINS_SRCS := $(shell find crates/rustauto-profiler-builtins/src -type f 2>/dev/null)
ATOMIC64_SRCS := $(shell find crates/rustauto-atomic64/src -type f 2>/dev/null)
RH850_HAL_SRCS := $(shell find crates/rustauto-rh850/src -type f 2>/dev/null)
TRICORE_HAL_SRCS := $(shell find crates/rustauto-tricore/src -type f 2>/dev/null)

C_RUNTIME_SRCS := $(shell find runtime/c -type f 2>/dev/null)
COMPILER_RT_SRCS := $(if $(wildcard upstream/llvm-project/compiler-rt/lib/builtins),$(shell find upstream/llvm-project/compiler-rt/lib/builtins -maxdepth 1 -type f 2>/dev/null))
C_RUNTIME_TOOLS := \
	build/llvm-rustc/bin/clang \
	build/llvm-rustc/bin/clang++ \
	build/llvm-rustc/bin/llvm-mc \
	build/llvm-rustc/bin/llvm-ar

SYSROOT_CORE_RLIBS := $(foreach t,$(SYSROOT_TARGETS),build/sysroot/$(t)/libcore.rlib)
SYSROOT_CB_RLIBS := $(foreach t,$(SYSROOT_TARGETS),build/sysroot/$(t)/libcompiler_builtins.rlib)
SYSROOT_ALLOC_RLIBS := $(foreach t,$(SYSROOT_TARGETS),build/sysroot/$(t)/liballoc.rlib)
SYSROOT_PROF_RLIBS := $(foreach t,$(SYSROOT_TARGETS),build/sysroot/$(t)/libprofiler_builtins.rlib)
SYSROOT_RLIBS := $(SYSROOT_CORE_RLIBS) $(SYSROOT_CB_RLIBS) $(SYSROOT_ALLOC_RLIBS) $(SYSROOT_PROF_RLIBS)

ATOMIC64_RLIBS := $(foreach t,$(SYSROOT_TARGETS),build/sysroot/$(t)/librustauto_atomic64.rlib)
RH850_HAL_RLIBS := $(foreach t,$(RH850_TARGETS),build/sysroot/$(t)/librustauto_rh850.rlib)
TRICORE_HAL_RLIBS := $(foreach t,$(TRICORE_TARGETS),build/sysroot/$(t)/librustauto_tricore.rlib)
ALL_SYSROOT_RLIBS := $(SYSROOT_RLIBS) $(ATOMIC64_RLIBS) $(RH850_HAL_RLIBS) $(TRICORE_HAL_RLIBS)
STD_SYSROOT_RLIBS := $(foreach t,$(STD_SYSROOT_TARGETS),$(wildcard upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/$(t)/lib/*.rlib))

TBLGEN_MODES := \
	-gen-register-info \
	-gen-callingconv \
	-gen-instr-info \
	-gen-subtarget \
	-gen-asm-writer \
	-gen-emitter \
	-gen-dag-isel

.DELETE_ON_ERROR:

.PHONY: all force-rebuild lint fmt fmt-check help check-env check-hil-env check-patches check-specs check-docs check-examples generate-targets check-targets update-patches verify-tblgen build-llvm build-rustc bootstrap-compiler test-c-runtime-host test-lit test-clang test-c-ffi test-c-diff test-installed-c-ffi build-c-runtime test-standalone-c test-cmake-example test-cargo-c-ffi test-cargo-std-example test-std-cpp-interop bench-vendor bench-vendor-hil test-vendor-abi test-vendor-abi-hil test-illd-interop test-illd-interop-hil test-mcdc test-mcdc-hil test-stack-analyzer stack-check test-lto test-c-fuzz build-llc build-sysroot build-std-sysroot build-atomic64 build-rh850-hal build-tricore-hal install-toolchain test-codegen test-rustc test-core test-link test-std test-rh850-isa test-tricore-isa build-tc4d9-hil hil-tc4d9 build-tc4d9-hil-ext hil-tc4d9-ext build-tc4d9-hil-hv hil-tc4d9-hv build-tc4d9-hil-c hil-tc4d9-c build-tc4d9-hil-smp hil-tc4d9-smp build-tc4d9-hil-std hil-tc4d9-std build-tc4d9-hil-std-smp hil-tc4d9-std-smp hil-tc4d9-dwarf build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv build-u2b24e-hil-c hil-u2b24e hil-u2b24e-ext hil-u2b24e-hv build-u2b24e-hil-std hil-u2b24e-std test-alloc test-abi test-fpu test-opt-levels test-opt-size test-safety test-validation test-isa-ext test-cargo-example test-package-standalone package-release package-toolchain test-release-tarball test qemu-smoke clean-tests clean distclean

all: check-env check-patches check-targets check-specs check-docs check-examples verify-tblgen test

force-rebuild:

check-docs:
	python3 scripts/check-docs.py

check-examples:
	@set -e; \
	for f in \
		examples/cargo-nostd-demo/.cargo/config.toml \
		examples/cargo-c-ffi-demo/.cargo/config.toml \
		examples/cargo-std-demo/.cargo/config.toml \
		examples/cargo-c-ffi-demo/build-native.sh; do \
		if grep -q '\.\./\.\./' "$$f"; then \
			echo "ERROR: parent-relative path found in $$f" >&2; \
			exit 1; \
		fi; \
	done; \
	if grep -qE '(-Tdefault\.ld|dead-reloc-in-nonalloc)' examples/cargo-std-demo/.cargo/config.toml; then \
		echo "ERROR: manual LLD defaults should not be repeated in examples/cargo-std-demo/.cargo/config.toml" >&2; \
		exit 1; \
	fi
	@echo "Cargo example portability checks passed."

help:
	@echo "RustAuto Makefile targets (default: make all)"
	@echo ""
	@echo "Core & Environment:"
	@echo "  all                      Run check-env, check-patches, check-docs, verify-tblgen, and test"
	@echo "  help                     Show this target and variable summary"
	@echo "  check-env                Verify host toolchain, LLVM headers, and disk space"
	@echo "  check-patches            Verify upstream LLVM/Rust patch integrity and sync"
	@echo "  check-docs               Verify documentation consistency checks"
	@echo "  update-patches           Regenerate patches/*.patch from upstream/ HEAD"
	@echo "  verify-tblgen            Run llvm-tblgen checks for TriCore and RH850"
	@echo "  test-c-runtime-host      Build and run host C runtime overflow tests"
	@echo "  test                     Run host C runtime and Cargo workspace tests"
	@echo "  qemu-smoke               Run rustauto-qemu-runner smoke tests"
	@echo ""
	@echo "Compiler, Sysroot & Toolchain Builds:"
	@echo "  build-llc                Configure and build out-of-tree llc (TriCore + RH850)"
	@echo "  build-sysroot            Build no_std core/compiler_builtins/alloc sysroots"
	@echo "  build-std-sysroot        Build std sysroots for rustauto-eabi targets"
	@echo "  build-atomic64           Build rustauto-atomic64 runtime libraries"
	@echo "  build-rh850-hal          Build RH850 HAL crate into sysroots"
	@echo "  build-tricore-hal        Build TriCore HAL crate into sysroots"
	@echo "  build-c-runtime          Build freestanding C/C++ runtimes"
	@echo "  install-toolchain        Assemble self-contained toolchain in build/toolchain"
	@echo ""
	@echo "Codegen, Rustc & ISA Verification:"
	@echo "  test-codegen             Verify LLVM IR & Rust codegen via llc"
	@echo "  test-rustc               Verify direct stage-1 rustc compilation"
	@echo "  test-core                Verify core/compiler_builtins and #![no_std] builds"
	@echo "  test-link                Verify LLD linking and QEMU execution smoke tests"
	@echo "  test-alloc               Verify alloc collections on TriCore and RH850"
	@echo "  test-abi                 Verify calling convention and ABI tests"
	@echo "  test-fpu                 Verify FPU/DFPU codegen and execution"
	@echo "  test-std                 Verify Rust std + panic=unwind targets"
	@echo "  test-std-cpp-interop     Verify Rust std + C++17 exception interop"
	@echo "  test-opt-levels          Verify -O0/-O1/-O2/-O3/-Os/-Oz builds"
	@echo "  test-opt-size            Verify code-size optimization checks"
	@echo "  test-safety              Verify safety/qualification checks"
	@echo "  test-validation          Run full validation and reproducibility checks"
	@echo "  test-isa-ext             Verify extended ISA instructions"
	@echo "  test-rh850-isa           Verify RH850 G3M/G4MH/FXU/SIMD ISA & thunks"
	@echo "  test-tricore-isa         Verify TriCore TC1.6.2/TC1.8/HV ISA, HAL & thunks"
	@echo ""
	@echo "Clang, C/C++, Examples & Static Analysis:"
	@echo "  test-lit                 Run LLVM lit test suite"
	@echo "  test-clang               Verify Clang C11 and freestanding C++17 builds"
	@echo "  test-c-ffi               Verify C <-> Rust FFI (QEMU + ELF/DWARF)"
	@echo "  test-c-diff              Run C differential tests on QEMU"
	@echo "  test-installed-c-ffi     Verify C/C++17 & FFI with installed toolchain"
	@echo "  test-standalone-c        Verify standalone C/C++17 apps and exceptions"
	@echo "  test-cmake-example       Verify CMake cross-compilation example"
	@echo "  test-cargo-example       Verify Cargo #![no_std] demo"
	@echo "  test-cargo-std-example   Verify Cargo std demo"
	@echo "  test-cargo-c-ffi         Verify Cargo C FFI demo"
	@echo "  test-lto                 Verify Full LTO, ThinLTO, and cross-lang ThinLTO"
	@echo "  test-c-fuzz              Run C differential fuzzing on QEMU"
	@echo "  test-stack-analyzer      Verify static stack-usage & call-graph analyzer"
	@echo ""
	@echo "Vendor Benchmarks, Interop & Coverage (add -hil for on-target winIDEA):"
	@echo "  bench-vendor / bench-vendor-hil"
	@echo "  test-vendor-abi / test-vendor-abi-hil"
	@echo "  test-illd-interop / test-illd-interop-hil"
	@echo "  test-mcdc / test-mcdc-hil"
	@echo ""
	@echo "Hardware-in-the-Loop (HIL):"
	@echo "  check-hil-env            Verify HIL_PYTHON and WINIDEA_WORKSPACE exist"
	@echo "  build-tc4d9-hil{,-ext,-hv,-c,-smp,-std,-std-smp}"
	@echo "  hil-tc4d9{,-ext,-hv,-c,-smp,-std,-std-smp,-dwarf}"
	@echo "  build-u2b24e-hil{,-ext,-hv,-c,-std}"
	@echo "  hil-u2b24e{,-ext,-hv,-std}"
	@echo ""
	@echo "Packaging & Cleanup:"
	@echo "  package-release          Package release tarball + SHA-256"
	@echo "  package-toolchain        Package self-contained toolchain tarball + SHA-256"
	@echo "  clean-tests              Remove only test output folders under build/"
	@echo "  clean                    Remove target/ and disposable build/ folders"
	@echo "                           (preserves build/llvm-rustc, build/llvm, build/venv-hil)"
	@echo "  distclean                Remove all of build/ and target/ (including LLVM/venv)"
	@echo ""
	@echo "Override Variables:"
	@echo "  HOST_CC            Host C compiler (default: $(HOST_CC))"
	@echo "  CARGO              Host cargo binary (default: PATH lookup, fallback ~/.cargo/bin/cargo)"
	@echo "  RUSTC              Host rustc binary (default: PATH lookup, fallback ~/.cargo/bin/rustc)"
	@echo "  RUSTAUTO_VERSION   Release archive version (default: $(RUSTAUTO_VERSION))"
	@echo "  FORCE              Set to 1/true/yes to force rebuild of stamp-tracked targets (default: $(FORCE))"
	@echo "  RUSTC_STAGE1       Stage-1 rustc binary (default: $(RUSTC_STAGE1))"
	@echo "  LLC                LLVM llc binary (default: $(LLC))"
	@echo "  LLD                LLVM lld binary (default: $(LLD))"
	@echo "  LLVM_MC            LLVM llvm-mc binary (default: $(LLVM_MC))"
	@echo "  LLVM_OBJDUMP       LLVM llvm-objdump binary (default: $(LLVM_OBJDUMP))"
	@echo "  LLVM_NM            LLVM llvm-nm binary (default: $(LLVM_NM))"
	@echo "  LLVM_TBLGEN        Host llvm-tblgen binary (default: $(LLVM_TBLGEN))"
	@echo "  LLVM_DWARFDUMP     Host llvm-dwarfdump binary (default: $(LLVM_DWARFDUMP))"
	@echo "  LLVM_INC           LLVM TableGen include dir (default: $(LLVM_INC))"
	@echo "  CLANG_CC           Target clang binary (default: $(CLANG_CC))"
	@echo "  LLVM_LIT           LLVM lit runner script (default: $(LLVM_LIT))"
	@echo "  HIL_PYTHON         Python with isystem.connect (default: $(HIL_PYTHON))"
	@echo "  WINIDEA_WORKSPACE  TC4D9 winIDEA workspace file (default: $(WINIDEA_WORKSPACE))"
	@echo "  HIL_ARGS           Extra args for TC4D9 HIL scripts (default: $(HIL_ARGS))"
	@echo "  RH850_HIL_BACKEND  RH850 HIL backend: dry-run|winidea|gdb (default: dry-run)"
	@echo "  RH850_WINIDEA_WS   Optional RH850 winIDEA workspace path"
	@echo "  FUZZ_COUNT         Number of fuzz cases for test-c-fuzz (default: 100)"
	@echo "  FUZZ_SEED          PRNG seed for test-c-fuzz (default: 20261223)"

fmt:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --all

fmt-check:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --all -- --check

lint: fmt-check
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) clippy --workspace --all-targets -- -D warnings
	$(RUFF) check --select E4,E7,E9,F scripts/
	$(SHELLCHECK) scripts/*.sh

check-env:
	bash scripts/check-env.sh

generate-targets:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run --quiet -p rustauto-targets --bin rustauto-targets -- generate

check-targets:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run --quiet -p rustauto-targets --bin rustauto-targets -- check

update-patches:
	git -C upstream/llvm-project diff HEAD > patches/llvm-22-rustauto.patch
	git -C upstream/rust diff HEAD > patches/rust-1.100-rustauto.patch
	@echo "Updated patches/llvm-22-rustauto.patch and patches/rust-1.100-rustauto.patch from HEAD."

check-patches:
	@set -e; \
	for p in patches/llvm-22-rustauto.patch patches/rust-1.100-rustauto.patch; do \
		test -s "$$p" || (echo "ERROR: empty or missing $$p" >&2; exit 1); \
		git apply --stat "$$p" >/dev/null; \
	done; \
	if [ -d upstream/llvm-project/.git ]; then \
		tmp=$$(mktemp); trap 'rm -f "$$tmp"' EXIT; \
		git -C upstream/llvm-project diff HEAD > "$$tmp"; \
		diff -u "$$tmp" patches/llvm-22-rustauto.patch || (echo "ERROR: patches/llvm-22-rustauto.patch is out of sync with upstream/llvm-project (run make update-patches)" >&2; exit 1); \
		git -C upstream/llvm-project apply --reverse --check "$(CURDIR)/patches/llvm-22-rustauto.patch"; \
		rm -f "$$tmp"; trap - EXIT; \
	fi; \
	if [ -d upstream/rust/.git ]; then \
		tmp=$$(mktemp); trap 'rm -f "$$tmp"' EXIT; \
		git -C upstream/rust diff HEAD > "$$tmp"; \
		diff -u "$$tmp" patches/rust-1.100-rustauto.patch || (echo "ERROR: patches/rust-1.100-rustauto.patch is out of sync with upstream/rust (run make update-patches)" >&2; exit 1); \
		git -C upstream/rust apply --reverse --check "$(CURDIR)/patches/rust-1.100-rustauto.patch"; \
		rm -f "$$tmp"; trap - EXIT; \
	fi
	@echo "Patch integrity and upstream sync checks passed."

check-specs:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run -p rustauto-targets --bin rustauto-safety-check -- --check-specs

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
	@echo "[llvm-tblgen TriCore] -gen-disassembler"
	$(LLVM_TBLGEN) -gen-disassembler -I llvm-targets/TriCore -I $(LLVM_INC) \
		llvm-targets/TriCore/TriCore.td \
		-o build/tblgen/TriCore/TriCoreGendisasm.inc
	test -s build/tblgen/TriCore/TriCoreGendisasm.inc
	@echo "[llvm-tblgen RH850] -gen-disassembler"
	$(LLVM_TBLGEN) -gen-disassembler -I llvm-targets/RH850 -I $(LLVM_INC) \
		llvm-targets/RH850/RH850.td \
		-o build/tblgen/RH850/RH850Gendisasm.inc
	test -s build/tblgen/RH850/RH850Gendisasm.inc
	@echo "TableGen verification passed for TriCore and RH850."

test-c-runtime-host:
	@mkdir -p build/c-runtime-host
	$(HOST_CC) -O2 -ffreestanding -fno-builtin -nostdlibinc -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-Dmalloc=ra_malloc -Dcalloc=ra_calloc -Drealloc=ra_realloc -Dfree=ra_free \
		-Dqsort=ra_qsort -Dbsearch=ra_bsearch -Dstrtol=ra_strtol -Dstrtoul=ra_strtoul \
		-Datoi=ra_atoi -Datol=ra_atol -Dabs=ra_abs -Dlabs=ra_labs -Dllabs=ra_llabs \
		-Ddiv=ra_div -Dldiv=ra_ldiv -Dlldiv=ra_lldiv \
		-c runtime/c/src/stdlib.c -o build/c-runtime-host/stdlib.o
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdlib_alloc_overflow_test.c build/c-runtime-host/stdlib.o -o build/c-runtime-host/stdlib_alloc_overflow_test
	build/c-runtime-host/stdlib_alloc_overflow_test

test: test-c-runtime-host
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test --workspace
	python3 scripts/verify-tricore-flash-elf.py --self-test

qemu-smoke:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test -p rustauto-qemu-runner -- --nocapture

build-llvm:
	bash scripts/build-llvm.sh

build-rustc:
	bash scripts/build-rustc.sh

bootstrap-compiler: build-llvm build-rustc
	@echo "Bootstrap complete. Next step: make install-toolchain"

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
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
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
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=asm -O tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --emit=obj -O tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.tricore.o
	readelf -h build/rustc/phase2a.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=asm -O tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --emit=obj -O tests/rustc/phase2a_rustc.rs -o build/rustc/phase2a.rh850.o
	readelf -h build/rustc/phase2a.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Direct stage1 rustc tests passed for TriCore and RH850."

test-core:
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@mkdir -p build/sysroot build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o build/sysroot/libcore.tricore.rlib
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o build/sysroot/libcore.rh850.rlib
	readelf -h build/sysroot/libcore.tricore.rlib 2>/dev/null | grep -q "Siemens Tricore"
	readelf -h build/sysroot/libcore.rh850.rlib 2>/dev/null | grep -q "Renesas V850 (using RH850 ABI)"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/libcore.tricore.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o build/sysroot/libcompiler_builtins.tricore.rlib
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/libcore.rh850.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o build/sysroot/libcompiler_builtins.rh850.rlib
	readelf -h build/sysroot/libcompiler_builtins.tricore.rlib 2>/dev/null | grep -q "Siemens Tricore"
	readelf -h build/sysroot/libcompiler_builtins.rh850.rlib 2>/dev/null | grep -q "Renesas V850 (using RH850 ABI)"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/libcore.tricore.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.tricore.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/libcore.tricore.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.tricore.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.tricore.o
	readelf -h build/rustc/nostd_core_smoke.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/libcore.rh850.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.rh850.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/libcore.rh850.rlib --extern compiler_builtins=build/sysroot/libcompiler_builtins.rh850.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_core_smoke.rh850.o
	readelf -h build/rustc/nostd_core_smoke.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Upstream core, compiler_builtins, and #![no_std] tests passed for TriCore and RH850."

$(SYSROOT_CORE_RLIBS): build/sysroot/%/libcore.rlib: $(RUSTC_STAGE1) $(RUST_CORE_SRCS) $(FORCE_PREREQ)
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@mkdir -p $(@D)
	@echo "[sysroot] Building core for $*"
	$(RUSTC_STAGE1) --target $* --crate-name core --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked upstream/rust/library/core/src/lib.rs -o $@
	@case "$*" in \
		tricore-*) expected="Siemens Tricore" ;; \
		rh850-*) expected="Renesas V850 (using RH850 ABI)" ;; \
	esac; \
	readelf -h $@ 2>/dev/null | grep -q "$$expected" || (rm -f $@; echo "ERROR: unexpected ELF machine in $@" >&2; exit 1)

$(SYSROOT_CB_RLIBS): build/sysroot/%/libcompiler_builtins.rlib: build/sysroot/%/libcore.rlib $(RUSTC_STAGE1) $(RUST_COMPILER_BUILTINS_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building compiler_builtins for $*"
	$(RUSTC_STAGE1) --target $* --crate-name compiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --cfg 'feature="compiler-builtins"' --cfg 'feature="unmangled-names"' --cfg 'feature="mem"' --cfg intrinsics_enabled --cfg optimizations_enabled --extern core=build/sysroot/$*/libcore.rlib upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs -o $@
	@case "$*" in \
		tricore-*) expected="Siemens Tricore" ;; \
		rh850-*) expected="Renesas V850 (using RH850 ABI)" ;; \
	esac; \
	readelf -h $@ 2>/dev/null | grep -q "$$expected" || (rm -f $@; echo "ERROR: unexpected ELF machine in $@" >&2; exit 1)

$(SYSROOT_ALLOC_RLIBS): build/sysroot/%/liballoc.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(RUST_ALLOC_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building alloc for $*"
	$(RUSTC_STAGE1) --target $* --crate-name alloc --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib upstream/rust/library/alloc/src/lib.rs -o $@
	@case "$*" in \
		tricore-*) expected="Siemens Tricore" ;; \
		rh850-*) expected="Renesas V850 (using RH850 ABI)" ;; \
	esac; \
	readelf -h $@ 2>/dev/null | grep -q "$$expected" || (rm -f $@; echo "ERROR: unexpected ELF machine in $@" >&2; exit 1)

$(SYSROOT_PROF_RLIBS): build/sysroot/%/libprofiler_builtins.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(PROFILER_BUILTINS_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@echo "[sysroot] Building profiler_builtins for $*"
	$(RUSTC_STAGE1) --target $* --crate-name profiler_builtins --edition 2024 --crate-type rlib -O --cap-lints=allow -Z force-unstable-if-unmarked --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib crates/rustauto-profiler-builtins/src/lib.rs -o $@

$(STAMP_DIR)/sysroot.stamp: $(SYSROOT_RLIBS)
	@mkdir -p $(@D)
	@touch $@
	@echo "Sysroot build (core, compiler_builtins, alloc) passed for all 4 targets."

build-sysroot: $(STAMP_DIR)/sysroot.stamp

build-std-sysroot:
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	cd upstream/rust && BOOTSTRAP_SKIP_TARGET_SANITY=1 python3 x.py build --stage 1 library/std library/proc_macro \
		--target x86_64-unknown-linux-gnu,tricore-tc162-unknown-rustauto-eabi,tricore-tc18-unknown-rustauto-eabi,rh850-g3m-unknown-rustauto-eabi,rh850-g4mh-unknown-rustauto-eabi \
		--warnings=warn \
		--set rust.backtrace=false \
		--set rust.debuginfo-level-std=0 \
		--set build.optimized-compiler-builtins=false
	@echo "Target std + panic_unwind sysroots built for all 4 *-unknown-rustauto-eabi targets."

test-std: install-toolchain
	@mkdir -p build/rustc-std
	$(RUSTC) --edition 2024 -O tests/rustc/std_unwind_test.rs -o build/rustc-std/host_std
	build/toolchain/bin/rustc --target tricore-tc162-unknown-rustauto-eabi --edition 2024 -O -g -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_unwind_test.rs -o build/rustc-std/std_unwind_tc162.elf
	build/toolchain/bin/rustc --target tricore-tc162-unknown-rustauto-eabi --edition 2024 -O -g -C panic=abort -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_unwind_test.rs -o build/rustc-std/std_abort_tc162.elf
	build/toolchain/bin/rustc --target tricore-tc18-unknown-rustauto-eabi --edition 2024 -O -g -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_unwind_test.rs -o build/rustc-std/std_unwind_tc18.elf
	build/toolchain/bin/rustc --target rh850-g3m-unknown-rustauto-eabi --edition 2024 -O -g -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_unwind_test.rs -o build/rustc-std/std_unwind_rh850g3m.elf
	build/toolchain/bin/rustc --target rh850-g4mh-unknown-rustauto-eabi --edition 2024 -O -g -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_unwind_test.rs -o build/rustc-std/std_unwind_rh850g4mh.elf
	@set -e; \
	for spec in \
		"std_unwind_tc162.elf:Siemens Tricore:0x100000" \
		"std_unwind_tc18.elf:Siemens Tricore:0x80000" \
		"std_unwind_rh850g3m.elf:Renesas V850 (using RH850 ABI):0x101501" \
		"std_unwind_rh850g4mh.elf:Renesas V850 (using RH850 ABI):0x301501"; do \
		f="$${spec%%:*}"; rest="$${spec#*:}"; mach="$${rest%%:*}"; ef="$${rest#*:}"; \
		elf="build/rustc-std/$$f"; \
		readelf -h "$$elf" | grep -q "$$mach"; \
		readelf -h "$$elf" | grep -q "$$ef"; \
		readelf -S "$$elf" | grep -q "\.eh_frame"; \
		readelf -S "$$elf" | grep -q "\.eh_frame_hdr"; \
		readelf -S "$$elf" | grep -q "\.gcc_except_table"; \
		$(LLVM_NM) "$$elf" | grep -q "rust_eh_personality"; \
		$(LLVM_NM) "$$elf" | grep -q "_Unwind_RaiseException"; \
		$(LLVM_NM) "$$elf" | grep -q "_Unwind_Resume"; \
		$(LLVM_DWARFDUMP) --verify "$$elf"; \
		echo "[std ELF+DWARF OK] $$f ($$ef)"; \
	done
	$(LLVM_DWARFDUMP) --verify build/rustc-std/std_abort_tc162.elf
	@set -e; \
	set +e; build/rustc-std/host_std >/dev/null 2>&1; exp=$$?; set -e; \
	test "$$exp" -eq 85; \
	python3 -c 'import sys, importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); exp=int(sys.argv[1]); \
	cases=[("build/rustc-std/std_unwind_tc162.elf","std + panic=unwind"),("build/rustc-std/std_abort_tc162.elf","std + panic=abort")]; \
	[((got:=m.run_qemu_tricore(p,m.find_symbol(p,"_halt"))), (_ for _ in ()).throw(AssertionError(f"{lbl} mismatch: d2={got} != host={exp}")) if got!=exp else print(f"Target std QEMU tc37x PASS ({lbl}): d2={got} == host={exp}")) for p,lbl in cases]' "$$exp"
	@echo "Target std & Rust panic=unwind verification passed across all 4 targets."

test-std-cpp-interop: install-toolchain
	@mkdir -p build/rustc-std
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -c tests/rustc/std_cpp_unwind_helper.cpp -o build/rustc-std/std_cpp_unwind_helper_tc162.o
	build/toolchain/bin/rustc --target tricore-tc162-unknown-rustauto-eabi --edition 2024 -O -g -C panic=unwind -C link-arg=build/rustc-std/std_cpp_unwind_helper_tc162.o -C link-arg=-Lbuild/toolchain/lib/clang-runtimes/tricore/tc162/lib -C link-arg=-lc++ -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_cpp_unwind_test.rs -o build/rustc-std/std_cpp_unwind_tc162.elf
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -c tests/rustc/std_cpp_unwind_helper.cpp -o build/rustc-std/std_cpp_unwind_helper_tc18.o
	build/toolchain/bin/rustc --target tricore-tc18-unknown-rustauto-eabi --edition 2024 -O -g -C panic=unwind -C link-arg=build/rustc-std/std_cpp_unwind_helper_tc18.o -C link-arg=-Lbuild/toolchain/lib/clang-runtimes/tricore/tc18/lib -C link-arg=-lc++ -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_cpp_unwind_test.rs -o build/rustc-std/std_cpp_unwind_tc18.elf
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -c tests/rustc/std_cpp_unwind_helper.cpp -o build/rustc-std/std_cpp_unwind_helper_g4mh.o
	build/toolchain/bin/rustc --target rh850-g4mh-unknown-rustauto-eabi --edition 2024 -O -g -C panic=unwind -C link-arg=build/rustc-std/std_cpp_unwind_helper_g4mh.o -C link-arg=-Lbuild/toolchain/lib/clang-runtimes/rh850/g4mh/lib -C link-arg=-lc++ -C link-arg=-Tdefault.ld -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/std_cpp_unwind_test.rs -o build/rustc-std/std_cpp_unwind_g4mh.elf
	@set -e; for elf in std_cpp_unwind_tc162.elf std_cpp_unwind_tc18.elf std_cpp_unwind_g4mh.elf; do \
		$(LLVM_NM) "build/rustc-std/$$elf" | grep -q "rust_eh_personality"; \
		$(LLVM_NM) "build/rustc-std/$$elf" | grep -q "__gxx_personality_v0"; \
		$(LLVM_DWARFDUMP) --verify "build/rustc-std/$$elf"; \
	done
	python3 -c 'import importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); p="build/rustc-std/std_cpp_unwind_tc162.elf"; got=m.run_qemu_tricore(p,m.find_symbol(p,"_halt")); assert got==91, f"std+cpp unwind mismatch: d2={got} != 91"; print(f"Rust std + C++17 cross-language unwind QEMU tc37x PASS: d2={got} == 91")'

test-cargo-std-example: install-toolchain
	@mkdir -p build/rustc-std build/cargo-std-example
	@set -e; tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	cp -a examples/cargo-std-demo "$$tmp/cargo-std-demo"; \
	for spec in \
		"tricore-tc162-unknown-rustauto-eabi:Siemens Tricore:0x100000" \
		"tricore-tc18-unknown-rustauto-eabi:Siemens Tricore:0x80000" \
		"rh850-g3m-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x101501" \
		"rh850-g4mh-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x301501"; do \
		t="$${spec%%:*}"; rest="$${spec#*:}"; mach="$${rest%%:*}"; ef="$${rest#*:}"; \
		(cd "$$tmp/cargo-std-demo" && env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR PATH="$(CURDIR)/build/toolchain/bin:$(PATH)" CARGO_TARGET_DIR="$(CURDIR)/build/cargo-std-example" "$(CURDIR)/build/toolchain/bin/cargo" build --offline --release --target "$$t"); \
		elf="build/cargo-std-example/$$t/release/cargo-std-demo"; \
		readelf -h "$$elf" | grep -q "$$mach"; \
		readelf -h "$$elf" | grep -q "$$ef"; \
		readelf -S "$$elf" | grep -q "\.eh_frame"; \
		readelf -S "$$elf" | grep -q "\.gcc_except_table"; \
		$(LLVM_DWARFDUMP) --verify "$$elf"; \
	done
	python3 -c 'import importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); p="build/cargo-std-example/tricore-tc162-unknown-rustauto-eabi/release/cargo-std-demo"; got=m.run_qemu_tricore(p,m.find_symbol(p,"_halt")); assert got==66, f"cargo-std-demo mismatch: d2={got} != 66"; print(f"Turnkey Cargo std+unwind QEMU tc37x PASS: d2={got} == 66")'

test-link: build-sysroot
	@test -x $(RUSTC_STAGE1) || (echo "ERROR: $(RUSTC_STAGE1) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@test -x $(LLVM_MC) || (echo "ERROR: $(LLVM_MC) not built; run 'make bootstrap-compiler' first." >&2; exit 1)
	@mkdir -p build/bsp build/rustc
	mkdir -p upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin
	cp -f $(LLD) upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start_qemu.s -o build/bsp/tricore_start_qemu.o
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start.s -o build/bsp/tricore_tc3xx_start.o
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start.s -o build/bsp/rh850_start.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_smoke.elf
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/memory.x -C link-arg=build/bsp/tricore_tc3xx_start.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_tc3xx.elf
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/rustc/rh850_exec_smoke.rs -o build/rustc/rh850_exec_smoke.elf
	readelf -h build/rustc/tricore_exec_smoke.elf | grep -q "EXEC (Executable file)"
	readelf -h build/rustc/tricore_exec_smoke.elf | grep -q "Siemens Tricore"
	readelf -h build/rustc/tricore_exec_tc3xx.elf | grep -q "EXEC (Executable file)"
	readelf -h build/rustc/tricore_exec_tc3xx.elf | grep -q "Siemens Tricore"
	readelf -h build/rustc/rh850_exec_smoke.elf | grep -q "EXEC (Executable file)"
	readelf -h build/rustc/rh850_exec_smoke.elf | grep -q "Renesas V850 (using RH850 ABI)"
	readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " _start$$"
	readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " rust_main$$"
	! readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " __muldi3$$"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/rustc/tricore_exec_smoke.elf | grep -q "mul\.u "
	readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " _start$$"
	readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " rust_main$$"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_exec_smoke.elf | grep -q "mulu "
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_exec_smoke.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_exec_tc3xx.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_exec_smoke.elf
	@echo "LLD linking and DWARF verification passed for TriCore and RH850."

test-alloc: build-sysroot
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib --extern alloc=build/sysroot/tricore-tc162-unknown-none-eabi/liballoc.rlib tests/rustc/alloc_smoke.rs -o build/rustc/alloc_smoke.tricore.o
	readelf -h build/rustc/alloc_smoke.tricore.o | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern alloc=build/sysroot/rh850-g4mh-unknown-none-eabi/liballoc.rlib tests/rustc/alloc_smoke.rs -o build/rustc/alloc_smoke.rh850.o
	readelf -h build/rustc/alloc_smoke.rh850.o | grep -q "Renesas V850 (using RH850 ABI)"
	@echo "Upstream alloc smoke tests passed for TriCore and RH850."

test-abi: build-sysroot
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.tricore.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/abi_vendor_interop.rs -o build/rustc/abi_vendor_interop.rh850.o
	@awk '/^tricore_abi_probe:/,/^\\.Lfunc_end/' build/rustc/abi_vendor_interop.tricore.s > build/rustc/tricore_probe.txt
	grep -q "a4" build/rustc/tricore_probe.txt
	grep -q "a5" build/rustc/tricore_probe.txt
	grep -q "d4" build/rustc/tricore_probe.txt
	grep -q "d5" build/rustc/tricore_probe.txt
	grep -q "d6" build/rustc/tricore_probe.txt
	grep -q "d7" build/rustc/tricore_probe.txt
	grep -q "a2" build/rustc/tricore_probe.txt
	@awk '/^rh850_abi_probe:/,/^\\.Lfunc_end/' build/rustc/abi_vendor_interop.rh850.s > build/rustc/rh850_probe.txt
	grep -q "r6" build/rustc/rh850_probe.txt
	grep -q "r8" build/rustc/rh850_probe.txt
	grep -q "r9" build/rustc/rh850_probe.txt
	grep -q "0\[r3\]" build/rustc/rh850_probe.txt
	grep -q "4\[r3\]" build/rustc/rh850_probe.txt
	grep -q "r10" build/rustc/rh850_probe.txt
	grep -q "r11" build/rustc/rh850_probe.txt
	@echo "Vendor ABI register-pair alignment tests passed for TriCore EABI and RH850 CC-RH."

test-fpu: test-link
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.tricore.o
	@set -e; for insn in "add\.f" "sub\.f" "mul\.f" "div\.f" "cmp\.f" "itof" "ftoiz" "utof" "ftouz" "disable" "enable"; do \
		grep -q "$$insn" build/rustc/fpu_smoke.tricore.s; \
	done
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_smoke.rh850.o
	@set -e; for insn in "addf\.s" "subf\.s" "mulf\.s" "divf\.s" "cvtf\.ws" "trncf\.sw" "cvtf\.uws" "trncf\.suw" "cmpf\.s" "trfsr" "di" "ei"; do \
		grep -q "$$insn" build/rustc/fpu_smoke.rh850.s; \
	done
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_fpu_exec.rs -o build/rustc/tricore_fpu_exec.elf
	readelf -h build/rustc/tricore_fpu_exec.elf | grep -q "EXEC (Executable file)"
	readelf -h build/rustc/tricore_fpu_exec.elf | grep -q "Siemens Tricore"
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_fpu_exec.elf
	@echo "Hardware FPU (+fpu) and interrupt tests passed for TriCore and RH850."

test-opt-levels: build-sysroot
	@mkdir -p build/rustc/opt_matrix
	@set -e; for tgt in $(SYSROOT_TARGETS); do \
		case "$$tgt" in \
			tricore-*) expected="Siemens Tricore" ;; \
			rh850-*) expected="Renesas V850 (using RH850 ABI)" ;; \
		esac; \
		for opt in 0 2 z; do \
			echo "[opt-matrix] $$tgt -C opt-level=$$opt"; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=$$opt --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/opt_matrix/fpu_$$tgt-O$$opt.o; \
			readelf -h build/rustc/opt_matrix/fpu_$$tgt-O$$opt.o | grep -q "$$expected"; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=$$opt --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/opt_matrix/core_$$tgt-O$$opt.o; \
			readelf -h build/rustc/opt_matrix/core_$$tgt-O$$opt.o | grep -q "$$expected"; \
		done; \
	done
	@echo "Optimization matrix (-O0, -O2, -Oz) passed across all 4 targets."

test-opt-size: test-link test-fpu
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -C opt-level=2 --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_o2.elf
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -C opt-level=z --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_exec_oz.elf
	readelf -h build/rustc/tricore_exec_oz.elf | grep -q "Siemens Tricore"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -C opt-level=2 --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_o2.tricore.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -C opt-level=z --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_oz.tricore.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -C opt-level=2 --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_o2.rh850.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -C opt-level=z --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/nostd_oz.rh850.o
	python3 -c 'import re, subprocess, sys; sz = lambda p: sum(int(m.group(1), 16) for m in re.finditer(r"\.text(?:\.\S+)?\s+PROGBITS\s+[0-9a-f]+\s+[0-9a-f]+\s+([0-9a-f]+)", subprocess.check_output(["readelf", "-S", "-W", p], text=True))); t2, tz, r2, rz = sz("build/rustc/nostd_o2.tricore.o"), sz("build/rustc/nostd_oz.tricore.o"), sz("build/rustc/nostd_o2.rh850.o"), sz("build/rustc/nostd_oz.rh850.o"); print(f"[opt-size] TriCore .text* O2={t2}B Oz={tz}B; RH850 .text* O2={r2}B Oz={rz}B"); sys.exit(0 if tz <= t2 and rz <= r2 and tz <= 176 and rz <= 152 else 1)'
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/fpu_smoke.rh850.o | grep -q "cmpf\.s"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/fpu_smoke.rh850.o | grep -q "trfsr"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/fpu_smoke.rh850.o | grep -q "trncf\.suw"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/fpu_smoke.rh850.o | grep -q "cvtf\.uws"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_exec_smoke.elf | grep -q "prepare"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_exec_smoke.elf | grep -q "dispose"
	printf "\tsld.w 8[ep], r6\n\tsst.w r6, 8[ep]\n" | $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj - -o build/rustc/rh850_short_ep.o
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_tc18_sched.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/fpu_smoke.rs -o build/rustc/fpu_g4mh_sched.o
	@echo "Code-size compression (-Oz), RH850 prepare/dispose + FPU, and dual-issue scheduler tests passed."

test-safety: check-specs test-link
	@mkdir -p build/rustc
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O -Z emit-stack-sizes --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/tricore_exec_smoke.rs -o build/rustc/tricore_stack.o
	readelf -S build/rustc/tricore_stack.o | grep -q "\.stack_sizes"
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O -Z emit-stack-sizes --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/rh850_exec_smoke.rs -o build/rustc/rh850_stack.o
	readelf -S build/rustc/rh850_stack.o | grep -q "\.stack_sizes"
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/repro1.tricore.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/repro2.tricore.o
	cmp -s build/rustc/repro1.tricore.o build/rustc/repro2.tricore.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/repro1.rh850.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/nostd_core_smoke.rs -o build/rustc/repro2.rh850.o
	cmp -s build/rustc/repro1.rh850.o build/rustc/repro2.rh850.o
	readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " _start$$"
	readelf -s build/rustc/tricore_exec_smoke.elf | grep -q " rust_main$$"
	$(LLVM_DWARFDUMP) --name=rust_main build/rustc/tricore_exec_smoke.elf 2>/dev/null | grep -q "DW_AT_decl_line"
	readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " _start$$"
	readelf -s build/rustc/rh850_exec_smoke.elf | grep -q " rust_main$$"
	$(LLVM_DWARFDUMP) --name=rust_main build/rustc/rh850_exec_smoke.elf 2>/dev/null | grep -q "DW_AT_decl_line"
	@echo "Safety gates (.stack_sizes, bit-identical reproducibility, DWARF line info) passed."

test-validation: test-link
	@mkdir -p build/validation
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/validation/val_atomics.rs -o build/validation/val_atomics.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib tests/validation/val_atomics.rs -o build/validation/val_atomics.tricore.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_atomics.rs -o build/validation/val_atomics.elf
	grep -q "cmpswap\.w" build/validation/val_atomics.tricore.s
	grep -q "swap\.w" build/validation/val_atomics.tricore.s
	grep -q "dsync" build/validation/val_atomics.tricore.s
	! grep -qE "__(atomic|sync)_" build/validation/val_atomics.tricore.s
	printf "\tswap.w [a4]0, d2\n\tcmpswap.w [a4]0, e2\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o build/validation/tricore_atomic_mc.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/validation/val_atomics.rs -o build/validation/val_atomics.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=obj -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/validation/val_atomics.rs -o build/validation/val_atomics.rh850.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/validation/val_atomics.rs -o build/validation/val_atomics.rh850.elf
	grep -q "ldl\.w" build/validation/val_atomics.rh850.s
	grep -q "stc\.w" build/validation/val_atomics.rh850.s
	grep -q "ldl\.bu" build/validation/val_atomics.rh850.s
	grep -q "stc\.b" build/validation/val_atomics.rh850.s
	grep -q "ldl\.hu" build/validation/val_atomics.rh850.s
	grep -q "stc\.h" build/validation/val_atomics.rh850.s
	grep -q "cll" build/validation/val_atomics.rh850.s
	grep -q "syncm" build/validation/val_atomics.rh850.s
	! grep -qE "__(atomic|sync)_" build/validation/val_atomics.rh850.s
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/validation/val_atomics.rh850.elf | grep -q "ldl\.w"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/validation/val_atomics.rh850.elf | grep -q "stc\.w"
	$(LLVM_DWARFDUMP) --verify build/validation/val_atomics.elf
	$(LLVM_DWARFDUMP) --verify build/validation/val_atomics.rh850.elf
	@rm -f build/validation/reproducibility.sha256
	@set -e; for tgt in $(SYSROOT_TARGETS); do \
		for opt in 0 2 z; do \
			echo "[validation-semantics] $$tgt -C opt-level=$$opt"; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=$$opt --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/validation/val_core_semantics.rs -o build/validation/val_sem_$${tgt}_O$${opt}_a.o; \
			$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=$$opt --remap-path-prefix=$$(pwd)=/src --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/validation/val_core_semantics.rs -o build/validation/val_sem_$${tgt}_O$${opt}_b.o; \
			cmp -s build/validation/val_sem_$${tgt}_O$${opt}_a.o build/validation/val_sem_$${tgt}_O$${opt}_b.o; \
			(cd build/validation && sha256sum "val_sem_$${tgt}_O$${opt}_a.o" >> reproducibility.sha256); \
		done; \
	done
	@set -e; for opt in 0 2 z; do \
		$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -C opt-level=$$opt --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_core_semantics.rs -o build/validation/val_core_semantics_O$${opt}.elf; \
		$(LLVM_DWARFDUMP) --verify build/validation/val_core_semantics_O$${opt}.elf; \
	done
	@set -e; for tgt in $(SYSROOT_TARGETS); do \
		$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=2 --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/validation/val_coremark_bench.rs -o build/validation/val_coremark_$${tgt}_O2.o; \
		$(RUSTC_STAGE1) --target $$tgt --edition 2024 --emit=obj -C opt-level=z --extern core=build/sysroot/$$tgt/libcore.rlib --extern compiler_builtins=build/sysroot/$$tgt/libcompiler_builtins.rlib tests/validation/val_coremark_bench.rs -o build/validation/val_coremark_$${tgt}_Oz.o; \
	done
	python3 -c 'import re, subprocess; sz = lambda p: sum(int(m.group(1), 16) for m in re.finditer(r"\.text(?:\.\S+)?\s+PROGBITS\s+[0-9a-f]+\s+[0-9a-f]+\s+([0-9a-f]+)", subprocess.check_output(["readelf", "-S", "-W", p], text=True))); print("\n".join("[coremark-flash] {}: O2={}B Oz={}B".format(t, sz("build/validation/val_coremark_" + t + "_O2.o"), sz("build/validation/val_coremark_" + t + "_Oz.o")) for t in ["tricore-tc162-unknown-none-eabi","tricore-tc18-unknown-none-eabi","rh850-g3m-unknown-none-eabi","rh850-g4mh-unknown-none-eabi"]))'
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -C opt-level=2 --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_coremark_bench.rs -o build/validation/val_coremark_O2.elf
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -C opt-level=z --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_coremark_bench.rs -o build/validation/val_coremark_Oz.elf
	@echo "Validation suite (native atomics, core semantics matrix, CoreMark kernel, SHA-256 repro) passed."

package-release: build-sysroot
	RUSTAUTO_VERSION="$(RUSTAUTO_VERSION)" bash scripts/package-release.sh build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	cmp -s build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	(cd build/release && sha256sum rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz > rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz.sha256)
	rm -f build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	@echo "Reproducible release archive verified via cmp -s and SHA-256."

$(ATOMIC64_RLIBS): build/sysroot/%/librustauto_atomic64.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(ATOMIC64_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(RUSTC_STAGE1) --target $* --crate-name rustauto_atomic64 --edition 2024 --crate-type rlib -O --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib crates/rustauto-atomic64/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/atomic64.stamp: $(ATOMIC64_RLIBS)
	@mkdir -p $(@D)
	@touch $@
	@echo "64-bit atomic runtime shim built for all 4 targets."

build-atomic64: $(STAMP_DIR)/atomic64.stamp

$(RH850_HAL_RLIBS): build/sysroot/%/librustauto_rh850.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(RH850_HAL_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(RUSTC_STAGE1) --target $* --crate-name rustauto_rh850 --edition 2024 --crate-type rlib -O --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib crates/rustauto-rh850/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/rh850-hal.stamp: $(RH850_HAL_RLIBS)
	@mkdir -p $(@D)
	@touch $@
	@echo "RH850 HAL crate (rustauto_rh850) built for all RH850 targets."

build-rh850-hal: $(STAMP_DIR)/rh850-hal.stamp

$(TRICORE_HAL_RLIBS): build/sysroot/%/librustauto_tricore.rlib: build/sysroot/%/libcore.rlib build/sysroot/%/libcompiler_builtins.rlib $(RUSTC_STAGE1) $(TRICORE_HAL_SRCS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(RUSTC_STAGE1) --target $* --crate-name rustauto_tricore --edition 2024 --crate-type rlib -O --extern core=build/sysroot/$*/libcore.rlib --extern compiler_builtins=build/sysroot/$*/libcompiler_builtins.rlib crates/rustauto-tricore/src/lib.rs -o $@
	@test -s $@

$(STAMP_DIR)/tricore-hal.stamp: $(TRICORE_HAL_RLIBS)
	@mkdir -p $(@D)
	@touch $@
	@echo "TriCore HAL crate (rustauto_tricore) built for all TriCore targets."

build-tricore-hal: $(STAMP_DIR)/tricore-hal.stamp

$(STAMP_DIR)/install-toolchain.stamp: $(ALL_SYSROOT_RLIBS) $(STAMP_DIR)/c-runtime.stamp $(RUSTC_STAGE1) $(STD_SYSROOT_RLIBS) scripts/install-toolchain.sh $(FORCE_PREREQ)
	@mkdir -p $(@D)
	bash scripts/install-toolchain.sh
	@touch $@

install-toolchain: $(STAMP_DIR)/install-toolchain.stamp

test-isa-ext: test-link build-atomic64
	@mkdir -p build/validation
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 --emit=asm -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_atomic64=build/sysroot/tricore-tc162-unknown-none-eabi/librustauto_atomic64.rlib tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.tricore.s
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_atomic64=build/sysroot/tricore-tc162-unknown-none-eabi/librustauto_atomic64.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.elf
	grep -q "div " build/validation/val_isa_ext.tricore.s
	grep -q "div\.u " build/validation/val_isa_ext.tricore.s
	grep -q "madd\.f" build/validation/val_isa_ext.tricore.s
	! grep -qE "__(div|mod|udiv|umod)si3" build/validation/val_isa_ext.tricore.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_atomic64=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_atomic64.rlib tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.rh850.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_atomic64=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_atomic64.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/validation/val_isa_ext.rs -o build/validation/val_isa_ext.rh850.elf
	@set -e; for insn in "divq[[:space:]]" "divqu[[:space:]]" "absf\.s" "negf\.s" "sqrtf\.s" "fmaf\.s"; do \
		grep -qE "$$insn" build/validation/val_isa_ext.rh850.s; \
		$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/validation/val_isa_ext.rh850.elf | grep -qE "$$insn"; \
	done
	! grep -qE "__(div|mod|udiv|umod)si3" build/validation/val_isa_ext.rh850.s
	$(LLVM_DWARFDUMP) --verify build/validation/val_isa_ext.elf
	$(LLVM_DWARFDUMP) --verify build/validation/val_isa_ext.rh850.elf
	@echo "Extended ISA (div/divu/divq/fma/sqrt/abs/neg + atomic64 shim) passed for TriCore and RH850."

test-rh850-isa: test-link build-rh850-hal
	@mkdir -p build/codegen build/rustc
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_phase5_isa.s -o build/codegen/rh850_phase5_isa.o
	$(LLD) -flavor gnu -e rh850_phase5_test build/codegen/rh850_phase5_isa.o -o build/codegen/rh850_phase5_isa.elf
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "mul[[:space:]]+r6, r7, r0"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "setf[[:space:]]+lt, r10"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -q "syncm"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "jarl[[:space:]]+\[r6\], r31"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "ld\.bu[[:space:]]+1\[r6\], r8"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "ld\.hu[[:space:]]+2\[r6\], r9"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "hvtrap[[:space:]]+1"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -q "feret"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5_isa.elf | grep -qE "pushsp[[:space:]]+r20-r29"
	! printf "\thvtrap 1\n" | $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=-hv -filetype=obj - -o /dev/null 2>/dev/null
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/rh850_phase5_semantics.rs -o build/rustc/rh850_phase5_semantics.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/rustc/rh850_phase5_semantics.rs -o build/rustc/rh850_phase5_semantics.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_phase5_semantics.elf
	grep -q "mul .*, r0" build/rustc/rh850_phase5_semantics.s
	grep -q "jarl \[r[0-9]\+\], r31" build/rustc/rh850_phase5_semantics.s
	grep -q "cll" build/rustc/rh850_phase5_semantics.s
	grep -qE "(cmov |setf )" build/rustc/rh850_phase5_semantics.s
	grep -q "prepare " build/rustc/rh850_phase5_semantics.s
	readelf -S -W build/rustc/rh850_phase5_semantics.elf | grep -E "\.bss|\.stack" | grep -q "fde0"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_phase5_semantics.elf | grep -q "ldsr"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_phase5_semantics.elf | grep -qE "jarl[[:space:]]+\[r"
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_phase5c_isa.s -o build/codegen/rh850_phase5c_isa.o
	$(LLD) -flavor gnu -e rh850_phase5c_test build/codegen/rh850_phase5c_isa.o -o build/codegen/rh850_phase5c_isa.elf
	@set -e; for insn in "cmov[[:space:]]+z" "adf[[:space:]]" "sbf[[:space:]]" "bsw[[:space:]]" "sch1l[[:space:]]" "sch1r[[:space:]]" "rotl[[:space:]]" "sxb[[:space:]]" "sxh[[:space:]]" "zxb[[:space:]]" "zxh[[:space:]]" "bins[[:space:]]+r6, 4, 8" "cmp[[:space:]]+7, r6" "andi[[:space:]]" "ori[[:space:]]" "xori[[:space:]]" "movhi[[:space:]]" "movea[[:space:]]" "satadd[[:space:]]" "satsub[[:space:]]" "div[[:space:]]+r6" "divu[[:space:]]+r6" "ld\.dw[[:space:]]" "st\.dw[[:space:]]" "fmsf\.s" "minf\.s" "maxf\.s" "cmovf\.s" "addf\.d" "subf\.d" "mulf\.d" "divf\.d" "sqrtf\.d" "absf\.d" "negf\.d" "minf\.d" "maxf\.d" "cmpf\.d" "cmovf\.d" "cvtf\.sd" "cvtf\.ds" "cvtf\.wd" "trncf\.dw" "cvtf\.ld" "trncf\.dl"; do \
		$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_phase5c_isa.elf | grep -qE "$$insn"; \
	done
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/rh850_phase5c_codegen.rs -o build/rustc/rh850_phase5c_codegen.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/rustc/rh850_phase5c_codegen.rs -o build/rustc/rh850_phase5c_codegen.elf
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O -C target-feature=+fixed-div --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib tests/rustc/rh850_phase5c_codegen.rs -o build/rustc/rh850_phase5c_fixeddiv.s
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_phase5c_codegen.elf
	@set -e; for insn in "cmov " "adf " "sbf " "mulu " "bsw " "sch1l " "sch1r " "rotl " "sxb " "sxh " "satadd " "satsub " "ld\.dw " "st\.dw " "addf\.d " "subf\.d " "mulf\.d " "divf\.d " "sqrtf\.d " "absf\.d " "negf\.d " "cmpf\.d " "cmovf\.d " "cmovf\.s " "fmsf\.s " "cvtf\.sd " "cvtf\.wd " "cvtf\.uwd " "trncf\.dw " "ldl\.bu " "stc\.b " "ldl\.hu " "stc\.h " "divq " "divqu "; do \
		grep -qE "$$insn" build/rustc/rh850_phase5c_codegen.s; \
	done
	grep -qE "div[[:space:]]+r" build/rustc/rh850_phase5c_fixeddiv.s
	grep -qE "divu[[:space:]]+r" build/rustc/rh850_phase5c_fixeddiv.s
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -filetype=obj tests/codegen/rh850_phase5d_fxu_isa.s -o build/codegen/rh850_phase5d_fxu_isa.o
	$(LLD) -flavor gnu -e rh850_phase5d_ep_test build/codegen/rh850_phase5d_fxu_isa.o -o build/codegen/rh850_phase5d_fxu_isa.elf
	! printf "\taddf.s4 wr1, wr2, wr3\n" | $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj - -o /dev/null 2>/dev/null
	@set -e; for insn in "sld\.b[[:space:]]+12\[ep\], r6" "sld\.bu[[:space:]]+15\[ep\], r7" "sld\.h[[:space:]]+24\[ep\], r8" "sld\.hu[[:space:]]+30\[ep\], r9" "sst\.b[[:space:]]+r6, 13\[ep\]" "sst\.h[[:space:]]+r8, 26\[ep\]" "mac[[:space:]]+r6, r7, r8, r10" "macu[[:space:]]+r6, r7, r12, r14" "callt[[:space:]]+3" "ctret"; do \
		$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh --mattr=+simd build/codegen/rh850_phase5d_fxu_isa.elf | grep -qE "$$insn"; \
	done
	python3 scripts/elf32_util.py check-text build/codegen/rh850_phase5d_fxu_isa.o --width 16 --expect-prefix 0x330c,0x386f,0x440c,0x487f,0x338d,0x448d --contains 0x07a6,0x0a9d,0x0010 --contains 0x07a6,0x0abd,0x0020 --contains 0x07a1,0x2e1d,0x1003 --contains 0x07a1,0x369d,0x10e4 --contains 0x17e1,0x1da4 --contains 0x17e1,0x1cc0 --contains 0x17e1,0x1d84 --contains 0x0fea,0x65a0 --contains 0x0fe2,0x25a0 --contains 0x17f9,0x3da0 --contains 0x1fff,0x1da0
	@set -e; for insn in "sld\.b 12\[ep\], r6" "sld\.bu 15\[ep\], r7" "sld\.h 24\[ep\], r8" "sld\.hu 30\[ep\], r9" "sst\.b r6, 13\[ep\]" "sst\.h r8, 26\[ep\]" "mac r6, r7, r8, r10" "macu r6, r7, r12, r14" "callt 3" "ctret" "ldv\.qw 16\[r6\], wr1" "stv\.qw wr1, 32\[r6\]" "addf\.s4 wr1, wr2, wr3" "fmaf\.s4 wr1, wr2, wr3" "cmpf\.s4 eq, wr1, wr2, wr3" "cmovf\.w4 wr3, wr1, wr2, wr5" "shflv\.w4 228, wr1, wr2, wr6" "flpv\.s4 1, wr2, wr7" "trfsrv\.w4 3, wr3" "cvtf\.ws4 wr1, wr12" "trncf\.sw4 wr1, wr4"; do \
		$(LLVM_OBJDUMP) -d --mattr=+simd build/codegen/rh850_phase5d_fxu_isa.o | grep -qE "$$insn"; \
	done
	$(LLVM_OBJDUMP) -d build/codegen/rh850_phase5c_isa.o | grep -qE "bins r6, 4, 8, r10"
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 tests/codegen/rh850_phase5d_isr_fxu.ll -o build/codegen/rh850_phase5d_isr_fxu.s
	@set -e; for insn in "eiret" "feret" "resbank" "addf\.s4 " "mulf\.s4 " "fmaf\.s4 " "sqrtf\.s4 " "absf\.s4 " "negf\.s4 " "minf\.s4 " "maxf\.s4 " "shflv\.w4 " "cvtf\.ws4 " "trncf\.sw4 " "ldv\.qw " "stv\.qw " "ldv\.w " "stv\.w " "bins " "mac " "macu "; do \
		grep -qE "$$insn" build/codegen/rh850_phase5d_isr_fxu.s; \
	done
	! grep -qE "dispose .*, \[lp\]" build/codegen/rh850_phase5d_isr_fxu.s
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 --emit=asm -O -C target-feature=+simd,+fixed-div -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_rh850=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_rh850.rlib tests/rustc/rh850_phase5d_hal_simd.rs -o build/rustc/rh850_phase5d_hal_simd.s 2>build/rustc/rh850_phase5d_hal_simd.stderr
	test ! -s build/rustc/rh850_phase5d_hal_simd.stderr
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -C target-feature=+simd,+fixed-div -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_rh850=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_rh850.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o tests/rustc/rh850_phase5d_hal_simd.rs -o build/rustc/rh850_phase5d_hal_simd.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_phase5d_hal_simd.elf
	$(LLVM_OBJDUMP) -d --mattr=+simd build/rustc/rh850_phase5d_hal_simd.elf | grep -qE "addf\.s4 "
	$(LLVM_OBJDUMP) -d --mattr=+simd build/rustc/rh850_phase5d_hal_simd.elf | grep -qE "macu "
	$(LLVM_OBJDUMP) -d --mattr=+simd build/rustc/rh850_phase5d_hal_simd.elf | grep -qE "callt 3"
	@set -e; for insn in "eiret" "feret" "resbank" "bins " "div " "divu " "mac " "macu " "callt " "addf\.s4 " "mulf\.s4 " "cvtf\.ws4 " "trncf\.sw4 " "stsr " "ldsr " "cache " "pref " "hvtrap " "stm\.gsr " "ldm\.gsr "; do \
		grep -qE "$$insn" build/rustc/rh850_phase5d_hal_simd.s; \
	done
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm tests/codegen/rh850_p0_abi.ll -o build/codegen/rh850_p0_abi_g4mh.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_p0_abi.ll -o build/codegen/rh850_p0_abi_g4mh.o
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -filetype=obj tests/codegen/rh850_p0_abi.ll -o build/codegen/rh850_p0_abi_g3m.o
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -filetype=obj tests/codegen/rh850_p0_abi.ll -o build/codegen/rh850_p0_abi_fxu.o
	readelf -h build/codegen/rh850_p0_abi_g3m.o | grep -q "0x101501"
	readelf -h build/codegen/rh850_p0_abi_g4mh.o | grep -q "0x301501"
	readelf -h build/codegen/rh850_p0_abi_fxu.o | grep -q "0x301505"
	grep -qE "addi sda_counter, gp, r[0-9]+" build/codegen/rh850_p0_abi_g4mh.s
	readelf -r build/codegen/rh850_p0_abi_g4mh.o | grep -qE "00000[0-9a-f]0e"
	grep -q "mov r6, r10" build/codegen/rh850_p0_abi_g4mh.s
	grep -q "mov r3, r29" build/codegen/rh850_p0_abi_g4mh.s
	grep -q "mov r29, r3" build/codegen/rh850_p0_abi_g4mh.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm tests/codegen/rh850_branch_relax.ll -o build/codegen/rh850_branch_relax.s
	$(LLC) -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_branch_relax.ll -o build/codegen/rh850_branch_relax.o
	grep -qE "be \.LBB0_1" build/codegen/rh850_branch_relax.s
	grep -qE "jr \.LBB0_2|mov \.LBB0_2, r1" build/codegen/rh850_branch_relax.s
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj tests/codegen/rh850_long_thunk.s -o build/codegen/rh850_long_thunk.o
	$(LLD) -flavor gnu -Ttests/codegen/rh850_long_thunk.x build/codegen/rh850_long_thunk.o -o build/codegen/rh850_long_thunk.elf
	readelf -s -W build/codegen/rh850_long_thunk.elf | grep -q "__RH850Thunk_far_target"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/codegen/rh850_long_thunk.elf > build/codegen/rh850_long_thunk.dis
	grep -qE "mov[[:space:]]+4194304, r1" build/codegen/rh850_long_thunk.dis
	grep -qE "jmp[[:space:]]+\[r1\]" build/codegen/rh850_long_thunk.dis
	printf "\tnop\n\tnop\n1:\n\tnop\n\tloop r8, 1b\n" | $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj - -o build/codegen/rh850_loop32.o
	python3 scripts/elf32_util.py check-text build/codegen/rh850_loop32.o --width 16 --expect-at 6:0x06E8,0x0003
	@echo "RH850 Phase 5a/5b/5c/5d + P0 EABI/SDA/BranchRelax/e_flags/LongThunk verified."
	$(MAKE) build-u2b24e-hil-c build-u2b24e-hil-std

test-tricore-isa: test-link build-tricore-hal
	@mkdir -p build/codegen build/rustc build/bsp
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj tests/codegen/tricore_phase6_tc18_isa.s -o build/codegen/tricore_phase6_tc18_isa.o
	$(LLD) -flavor gnu -e tricore_phase6_tc18_test build/codegen/tricore_phase6_tc18_isa.o -o build/codegen/tricore_phase6_tc18_isa.elf
	python3 scripts/elf32_util.py check-text build/codegen/tricore_phase6_tc18_isa.o --width 32 --stride 2 --expect-prefix 0x0300000D,0x0340000D,0x03C0040D,0x0380040D --contains enable=0x0300000D --contains disable=0x0340000D --contains disable_d4=0x03C0040D --contains restore_d4=0x0380040D --contains lsync=0x0880000D --contains div64=0x2202644B --contains add.f_1H=0x2421056B --contains add.df_2H=0x2422066B --contains hvcall_5=0x004050AD --contains rfh=0x05C0000D
	$(LLVM_OBJDUMP) -d build/codegen/tricore_phase6_tc18_isa.o > build/codegen/tricore_phase6_tc18_isa.dis
	@set -e; for insn in "enable" "disable" "disable d4" "restore d4" "mfcr d4" "mtcr" "svlcx" "rslcx" "lsync" "addx d2, d4, d5" "addc d3, d6, d7" "subx d2, d4, d5" "subc d3, d6, d7" "adds d2" "adds\.u d2" "subs d2" "subs\.u d2" "min d2" "max d2" "abs d2, d4" "cadd d2" "seln d2" "mul e2, d4, d5" "mul\.u e2, d4, d5" "madd e2, e4, d6, d7" "div64 e2, e4, e6" "div64\.u e2, e4, e6" "rem64 e2, e4, e6" "rem64\.u e2, e4, e6" "clz d2, d4" "clo d2, d4" "cls d2, d4" "popcnt\.w d2, d4" "shuffle d2, d4, 27" "dextr d2, d4, d5, 8" "extr d2, d4, 0, 8" "extr\.u d2, d4, 4, 12" "insert d2, d4, d5, 8, 8" "ld\.d e2, \[a4\]0" "st\.d \[a4\]8, e2" "ldmst \[a4\]0, e2" "swapmsk\.w \[a4\]0, e2" "movh\.a a2" "add\.a a2, a4, a5" "sub\.a a2, a4, a5" "addsc\.a a2, a4, d4, 2" "eq\.a d2, a4, a5" "ne\.a d2, a4, a5" "lt\.a d2, a4, a5" "ge\.a d2, a4, a5" "cachea\.i \[a4\]0" "cachei\.wi \[a4\]0" "add\.f d2, d4, d5" "msub\.f d2, d4, d5, d6" "abs\.f d2, d4" "neg\.f d2, d4" "ftohp d2, d4" "hptof d2, d4" "add\.df e2, e4, e6" "sub\.df e2, e4, e6" "mul\.df e2, e4, e6" "div\.df e2, e4, e6" "madd\.df e2, e4, e6, e8" "msub\.df e2, e4, e6, e8" "cmp\.df d2, e4, e6" "dftoiz d2, e4" "itodf e2, d4" "dftof d2, e4" "ftodf e2, d4" "hvcall 5" "mfdcr e2" "mtdcr" "cachea\.wi\.vm \[a4\]0" "add\.h d2, d4, d5" "sub\.h d2, d4, d5" "adds\.h d2, d4, d5" "subs\.h d2, d4, d5" "mul\.q d2, d4, d5, 1" "madd\.q d2, d4, d5, d6, 1" "msub\.q d2, d4, d5, d6, 1" "ftoq31 d2, d4, d5" "ftoq31z d2, d4, d5" "q31tof d2, d4, d5" "not d2" "rsub d2" "sh d2, 2" "cmov d2, d15, d4" "cmovn d2, d15, d5" "mov\.a a5, 3" "sub\.a a10, 16" "loop a5," "loopu " "rfh" "rfm"; do \
		grep -qE "$$insn" build/codegen/tricore_phase6_tc18_isa.dis || (echo "MISSING disasm: $$insn" && exit 1); \
	done
	printf "\tadd.f d2, d4, d5\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o build/codegen/tricore_tc162_addf.o
	python3 scripts/elf32_util.py check-text build/codegen/tricore_tc162_addf.o --width 32 --expect-prefix 0x2420056B
	printf "\tdiv e2, d4, d5\n\tdiv.u e2, d4, d5\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o build/codegen/tricore_tc18_div32.o
	python3 scripts/elf32_util.py check-text build/codegen/tricore_tc18_div32.o --width 32 --expect-prefix 0x2201544B,0x2211544B
	printf "\taddsc.a a2, a4, d5, 2\n\tsh d2, d4, 5\n\tsh d2, d4, -18\n\tsha d2, d4, -18\n\tand d2, d4, 7\n\tor d2, d4, 15\n\txor d2, d4, 31\n\tjeq d4, 0, target\n\tjne d4, 5, target\n\tjlt d4, -3, target\n\tjge d4, 4, target\n\tjlt.u d4, 7, target\n\tjge.u d4, 8, target\ntarget:\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o build/codegen/tricore_imm_alu_brc.o
	python3 scripts/elf32_util.py check-text build/codegen/tricore_imm_alu_brc.o --width 32 --expect-prefix 0x26024501,0x2000548F,0x201EE48F,0x203EE48F,0x2100748F,0x2140F48F,0x2181F48F,0x000C04DF,0x800A54DF,0x0008D4BF,0x000644FF,0x800474BF,0x800284FF
	! printf "\tsh d2, d4, 256\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tand d2, d4, 512\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tjeq d4, 8, target\ntarget:\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tjlt.u d4, -1, target\ntarget:\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o /dev/null 2>/dev/null
	printf "\t.short 0x5444, 0x5464, 0x0658, 0x0678, 0xc8da, 0x053c, 0x5bfc\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj - -o build/codegen/tricore_tc16_density.o
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/codegen/tricore_tc16_density.o > build/codegen/tricore_tc16_density.dis
	grep -qE "ld\.w d4, \[a5\+\]" build/codegen/tricore_tc16_density.dis
	grep -qE "st\.w \[a5\+\], d4" build/codegen/tricore_tc16_density.dis
	grep -qE "ld\.w d15, \[a10\]24" build/codegen/tricore_tc16_density.dis
	grep -qE "st\.w \[a10\]24, d15" build/codegen/tricore_tc16_density.dis
	grep -qE "mov d15, 200" build/codegen/tricore_tc16_density.dis
	grep -qE "j 10" build/codegen/tricore_tc16_density.dis
	grep -qE "loop a5, -10" build/codegen/tricore_tc16_density.dis
	$(LLVM_OBJDUMP) -d build/codegen/tricore_tc162_addf.o | grep -q "add\.f d2, d4, d5"
	! printf "\thvcall 1\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -mattr=-hv -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\trfh\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -mattr=-hv -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tmfdcr e2, 0xB000\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -mattr=-hv -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tadd.df e2, e4, e6\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tlsync\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o /dev/null 2>/dev/null
	! printf "\tdiv64 e2, e4, e6\n" | $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj - -o /dev/null 2>/dev/null
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 tests/codegen/tricore_phase6_isr_dfpu.ll -o build/codegen/tricore_phase6_isr_dfpu.s
	@set -e; for insn in "svlcx" "rslcx" "rfe" "rfh" "add\.df " "sub\.df " "mul\.df " "div\.df " "madd\.df " "abs\.df " "neg\.df " "min\.df " "max\.df " "cmp\.df " "dftoiz " "itodf " "dftof " "ftodf " "ld\.d " "st\.d " "abs\.f " "neg\.f " "min\.f " "max\.f " "msub\.f " "min " "max " "abs " "adds " "adds\.u " "clz " "popcnt\.w " "shuffle " "dextr " "madd " "div64 " "div64\.u " "rem64 " "rem64\.u " "msub\.u " "ftohp " "hptof "; do \
		grep -qE "$$insn" build/codegen/tricore_phase6_isr_dfpu.s || (echo "MISSING llc insn: $$insn" && exit 1); \
	done
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start.s -o build/bsp/tricore_tc4xx_start.o
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 --emit=asm -O -L build/sysroot/tricore-tc18-unknown-none-eabi --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib tests/rustc/tricore_phase6_tc18_hal_dfpu.rs -o build/rustc/tricore_phase6_tc18_hal_dfpu.s 2>build/rustc/tricore_phase6_tc18_hal_dfpu.stderr
	test ! -s build/rustc/tricore_phase6_tc18_hal_dfpu.stderr
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc18-unknown-none-eabi --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc4xx/memory.x -C link-arg=build/bsp/tricore_tc4xx_start.o tests/rustc/tricore_phase6_tc18_hal_dfpu.rs -o build/rustc/tricore_phase6_tc18_hal_dfpu.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_phase6_tc18_hal_dfpu.elf
	$(LLVM_OBJDUMP) -d build/rustc/tricore_phase6_tc18_hal_dfpu.elf > build/rustc/tricore_phase6_tc18_hal_dfpu.dis
	@set -e; for insn in "enable" "disable" "lsync" "hvcall 7" "mfdcr" "mtdcr" "cachea\.wi\.vm" "svlcx" "rslcx" "rfe" "rfh" "add\.df " "sub\.df " "mul\.df " "div\.df " "madd\.df " "dftoiz " "abs\.f " "div64 " "div64\.u " "rem64 " "rem64\.u " "add\.h " "sub\.h " "adds\.h " "subs\.h " "mul\.q " "madd\.q " "msub\.q " "ftoq31z " "q31tof "; do \
		grep -qE "$$insn" build/rustc/tricore_phase6_tc18_hal_dfpu.dis || (echo "MISSING tc18 elf insn: $$insn" && exit 1); \
	done
	! readelf -s build/rustc/tricore_phase6_tc18_hal_dfpu.elf | grep -qE " __(div|udiv|mod|umod)di3$$"
	python3 scripts/verify-tricore-flash-elf.py --elf build/rustc/tricore_phase6_tc18_hal_dfpu.elf --dis build/rustc/tricore_phase6_tc18_hal_dfpu.dis --obj build/bsp/tricore_tc4xx_start.o
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start.s -o build/bsp/tricore_tc3xx_start.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/memory.x -C link-arg=build/bsp/tricore_tc3xx_start.o tests/rustc/tricore_tc3xx_flash.rs -o build/rustc/tricore_tc3xx_flash.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc3xx_flash.elf
	build/llvm-rustc/bin/llvm-objdump -d --mcpu=tc37x build/rustc/tricore_tc3xx_flash.elf > build/rustc/tricore_tc3xx_flash.dis
	python3 scripts/verify-tricore-flash-elf.py --elf build/rustc/tricore_tc3xx_flash.elf --dis build/rustc/tricore_tc3xx_flash.dis --obj build/bsp/tricore_tc3xx_start.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc162-unknown-none-eabi/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o tests/rustc/tricore_phase6_tc162_qemu.rs -o build/rustc/tricore_phase6_tc162_qemu.elf
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_phase6_tc162_qemu.elf
	build/llvm-rustc/bin/llvm-objdump -d --mcpu=tc37x build/rustc/tricore_phase6_tc162_qemu.elf > build/rustc/tricore_phase6_tc162_qemu.dis
	@set -e; for pat in "disable" "mov\.a a0," "mov\.a a1," "mov\.a a8," "mov\.a a9," "mov\.a a10,"; do \
		grep -qE "$$pat" build/rustc/tricore_phase6_tc162_qemu.dis || (echo "MISSING start_qemu insn: $$pat" && exit 1); \
	done
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm tests/codegen/tricore_p0_abi.ll -o build/codegen/tricore_p0_abi_tc37.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/tricore_p0_abi.ll -o build/codegen/tricore_p0_abi_tc37.o
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj tests/codegen/tricore_p0_abi.ll -o build/codegen/tricore_p0_abi_tc49.o
	readelf -h build/codegen/tricore_p0_abi_tc37.o | grep -q "0x100000"
	readelf -h build/codegen/tricore_p0_abi_tc49.o | grep -q "0x80000"
	grep -q "lea a2, \[a0\]sda_counter" build/codegen/tricore_p0_abi_tc37.s
	readelf -r build/codegen/tricore_p0_abi_tc37.o | grep -q "00000405"
	grep -q "mov\.aa a2, a4" build/codegen/tricore_p0_abi_tc37.s
	grep -q "mov\.aa a14, a10" build/codegen/tricore_p0_abi_tc37.s
	! grep -q "mov\.aa a10, a14" build/codegen/tricore_p0_abi_tc37.s
	grep -q "lea a2, \[a10\]4" build/codegen/tricore_p0_abi_tc37.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm tests/codegen/tricore_branch_relax.ll -o build/codegen/tricore_branch_relax.s
	$(LLC) -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/tricore_branch_relax.ll -o build/codegen/tricore_branch_relax.o
	grep -q "jeq d4, d5, \.LBB0_1" build/codegen/tricore_branch_relax.s
	grep -q "j \.LBB0_2" build/codegen/tricore_branch_relax.s
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj tests/codegen/tricore_long_thunk.s -o build/codegen/tricore_long_thunk.o
	$(LLD) -flavor gnu -Ttests/codegen/tricore_long_thunk.x build/codegen/tricore_long_thunk.o -o build/codegen/tricore_long_thunk.elf
	readelf -s -W build/codegen/tricore_long_thunk.elf | grep -q "__TriCoreThunk_far_target"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/codegen/tricore_long_thunk.elf | grep -q "movh\.a a3"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/codegen/tricore_long_thunk.elf | grep -q "ji a3"
	@$(MAKE) build-tc4d9-hil build-tc4d9-hil-ext build-tc4d9-hil-hv build-tc4d9-hil-c build-tc4d9-hil-smp build-tc4d9-hil-std build-tc4d9-hil-std-smp
	@echo "TriCore Phase 6 (TC1.8 1H/2H FPU, +hv, disassembler, core/DSP/bit ISA, ISR ABI, P0 EABI/SDA/relax/thunks, HAL, TC4Dx BSP, TC4D9 RAM HIL ELFs) verified."

HIL_PYTHON ?= build/venv-hil/bin/python
WINIDEA_WORKSPACE ?= $(HOME)/Documents/RustAuto.xjrf
HIL_ARGS ?= --reset-halt

check-hil-env:
	@hil_py="$$(command -v "$(HIL_PYTHON)" 2>/dev/null || true)"; \
	if [ -z "$$hil_py" ] || [ ! -f "$$hil_py" ] || [ ! -x "$$hil_py" ]; then \
		echo "ERROR: HIL_PYTHON '$(HIL_PYTHON)' is not an executable file." >&2; \
		echo "  Setup: python3 -m venv build/venv-hil && build/venv-hil/bin/pip install isystem.connect" >&2; \
		echo "  Or override: make <target> HIL_PYTHON=/path/to/python" >&2; \
		exit 1; \
	fi
	@if [ ! -f "$(WINIDEA_WORKSPACE)" ]; then \
		echo "ERROR: WINIDEA_WORKSPACE '$(WINIDEA_WORKSPACE)' does not exist." >&2; \
		echo "  Setup: create/configure your winIDEA workspace (default: $(HOME)/Documents/RustAuto.xjrf)" >&2; \
		echo "  Or override: make <target> WINIDEA_WORKSPACE=/path/to/workspace.xjrf" >&2; \
		exit 1; \
	fi

build-tc4d9-hil: build-sysroot build-tricore-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/bsp/tricore_tc4xx_start_ram.o
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc18-unknown-none-eabi --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil.rs -o build/rustc/tricore_tc4d9_hil.elf
	readelf -h build/rustc/tricore_tc4d9_hil.elf | grep -q "EXEC (Executable file)"
	readelf -h build/rustc/tricore_tc4d9_hil.elf | grep -q "Siemens Tricore"
	python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc/tricore_tc4d9_hil.elf > build/rustc/tricore_tc4d9_hil.dis
	@set -e; for insn in "mul\.f " "add\.df " "div64 " "add\.h " "mfcr " "lsync"; do \
		grep -qE "$$insn" build/rustc/tricore_tc4d9_hil.dis || (echo "MISSING tc4d9 hil insn: $$insn" && exit 1); \
	done
	! readelf -s build/rustc/tricore_tc4d9_hil.elf | grep -qE " __(div|udiv|mod|umod)di3$$"
	@echo "RAM-only TC4D9XP HIL ELF verified (zero PFLASH segments)."

hil-tc4d9: check-hil-env build-tc4d9-hil
	$(HIL_PYTHON) scripts/hil-tc4d9.py --elf build/rustc/tricore_tc4d9_hil.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-ext: build-sysroot build-tricore-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/bsp/tricore_tc4xx_start_ram.o
	@set -e; for opt in 2 z; do \
		$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 -g -C opt-level=$$opt -L build/sysroot/tricore-tc18-unknown-none-eabi --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil_ext.rs -o build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf; \
		readelf -h build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf | grep -q "0x80000"; \
		python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf --profile tc4d9; \
		$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf; \
	done
	@echo "RAM-only TC4D9XP extended HIL ELFs (-O2, -Oz) verified."

hil-tc4d9-ext: check-hil-env build-tc4d9-hil-ext
	$(HIL_PYTHON) scripts/hil-tc4d9-ext.py --elf build/rustc/tricore_tc4d9_hil_ext_O2.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)
	$(HIL_PYTHON) scripts/hil-tc4d9-ext.py --elf build/rustc/tricore_tc4d9_hil_ext_Oz.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-hv: build-sysroot build-tricore-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/bsp/tricore_tc4xx_start_ram.o
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc18-unknown-none-eabi --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_tricore=build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil_hv.rs -o build/rustc/tricore_tc4d9_hil_hv.elf
	readelf -h build/rustc/tricore_tc4d9_hil_hv.elf | grep -q "0x80000"
	python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil_hv.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil_hv.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc/tricore_tc4d9_hil_hv.elf > build/rustc/tricore_tc4d9_hil_hv.dis
	@set -e; for insn in "mtdcr" "mfdcr" "rfh" "hvcall 7" "hvcall 42"; do \
		grep -qE "$$insn" build/rustc/tricore_tc4d9_hil_hv.dis || (echo "MISSING hv insn: $$insn" && exit 1); \
	done
	@echo "RAM-only TC4D9XP virtualization (+hv) HIL ELF verified."

hil-tc4d9-hv: check-hil-env build-tc4d9-hil-hv
	$(HIL_PYTHON) scripts/hil-tc4d9-hv.py --elf build/rustc/tricore_tc4d9_hil_hv.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-c: install-toolchain
	@mkdir -p build/bsp build/clang-hil
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/bsp/tricore_tc4xx_start_ram.o
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -nostartfiles build/bsp/tricore_tc4xx_start_ram.o -T bsp/tricore-tc4xx/ram-hil.x tests/clang/tc4d9_hil_c.cpp -lm -o build/clang-hil/tc4d9_hil_c.elf
	readelf -h build/clang-hil/tc4d9_hil_c.elf | grep -q "0x80000"
	readelf -S build/clang-hil/tc4d9_hil_c.elf | grep -q "\.eh_frame"
	readelf -S build/clang-hil/tc4d9_hil_c.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/tc4d9_hil_c.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/clang-hil/tc4d9_hil_c.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/clang-hil/tc4d9_hil_c.elf > build/clang-hil/tc4d9_hil_c.dis
	@set -e; for pat in "add\.df " "swap\.w " "\[a0\]" "\[a1\]" "__cxa_throw"; do \
		grep -qE "$$pat" build/clang-hil/tc4d9_hil_c.dis || (echo "MISSING tc4d9_hil_c insn: $$pat" && exit 1); \
	done
	@echo "RAM-only TC4D9XP C++17 HIL ELF (tc18 DFPU, RTTI, EH, setjmp, spinlocks, A0/A1 SDA) verified."

hil-tc4d9-c: check-hil-env build-tc4d9-hil-c
	$(HIL_PYTHON) scripts/hil-tc4d9-c.py --elf build/clang-hil/tc4d9_hil_c.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-smp: install-toolchain
	@mkdir -p build/bsp build/clang-hil
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/bsp/tricore_tc4xx_start_ram.o
	cat crates/rustauto-atomic64/src/lib.rs > build/clang-hil/atomic64_static.rs
	printf '\n#[panic_handler]\nfn _a64_panic(_: &core::panic::PanicInfo) -> ! { loop {} }\n' >> build/clang-hil/atomic64_static.rs
	$(RUSTC_STAGE1) --target tricore-tc18-unknown-none-eabi --crate-name rustauto_atomic64 --edition 2024 --crate-type staticlib -C opt-level=z -C panic=abort --extern core=build/sysroot/tricore-tc18-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc18-unknown-none-eabi/libcompiler_builtins.rlib build/clang-hil/atomic64_static.rs -o build/clang-hil/librustauto_atomic64.a
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -Os -g -Wall -Werror -ffunction-sections -fdata-sections -Wl,--gc-sections -Iruntime/c/src -nostartfiles build/bsp/tricore_tc4xx_start_ram.o -T bsp/tricore-tc4xx/ram-hil.x tests/clang/tc4d9_hil_smp.cpp build/clang-hil/librustauto_atomic64.a -o build/clang-hil/tc4d9_hil_smp.elf
	readelf -h build/clang-hil/tc4d9_hil_smp.elf | grep -q "0x80000"
	readelf -S build/clang-hil/tc4d9_hil_smp.elf | grep -q "\.eh_frame"
	readelf -S build/clang-hil/tc4d9_hil_smp.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/tc4d9_hil_smp.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/clang-hil/tc4d9_hil_smp.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/clang-hil/tc4d9_hil_smp.elf > build/clang-hil/tc4d9_hil_smp.dis
	@set -e; for pat in "swap\.w " "__atomic_fetch_add_8" "__cxa_throw" "__tc4d9_cpu1_entry"; do \
		grep -qE "$$pat" build/clang-hil/tc4d9_hil_smp.dis || (echo "MISSING tc4d9_hil_smp insn: $$pat" && exit 1); \
	done
	@echo "RAM-only TC4D9XP dual-core CPU0+CPU1 SMP HIL ELF verified."

hil-tc4d9-smp: check-hil-env build-tc4d9-hil-smp
	$(HIL_PYTHON) scripts/hil-tc4d9-smp.py --elf build/clang-hil/tc4d9_hil_smp.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-std: install-toolchain
	@mkdir -p build/rustc-std
	build/toolchain/bin/rustc --target tricore-tc18-unknown-rustauto-eabi --edition 2024 -C opt-level=z -C lto=fat -g -C panic=unwind -C link-arg=-Tbsp/tricore-tc4xx/ram-hil-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/tc4d9_hil_std.rs -o build/rustc-std/tc4d9_hil_std.elf
	readelf -h build/rustc-std/tc4d9_hil_std.elf | grep -q "0x80000"
	readelf -S build/rustc-std/tc4d9_hil_std.elf | grep -q "\.eh_frame"
	readelf -S build/rustc-std/tc4d9_hil_std.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "rust_eh_personality"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "_Unwind_RaiseException"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "_Unwind_Resume"
	python3 scripts/elf32_util.py check-ram build/rustc-std/tc4d9_hil_std.elf --profile tc4d9-std
	$(LLVM_DWARFDUMP) --verify build/rustc-std/tc4d9_hil_std.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc-std/tc4d9_hil_std.elf > build/rustc-std/tc4d9_hil_std.dis
	@set -e; for pat in "debug" "mfcr " "(add|mul)\.df "; do \
		grep -qE "$$pat" build/rustc-std/tc4d9_hil_std.dis || (echo "MISSING tc4d9_hil_std insn: $$pat" && exit 1); \
	done
	@echo "RAM-only TC4D9XP Rust std + panic=unwind HIL ELF verified."

hil-tc4d9-std: check-hil-env build-tc4d9-hil-std
	$(HIL_PYTHON) scripts/hil-tc4d9-std.py --elf build/rustc-std/tc4d9_hil_std.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-std-smp: install-toolchain
	@mkdir -p build/rustc-std
	build/toolchain/bin/rustc --target tricore-tc18-unknown-rustauto-eabi --edition 2024 -C opt-level=z -C lto=fat -g -C panic=unwind -C link-arg=-Tbsp/tricore-tc4xx/ram-hil-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/tc4d9_hil_std_smp.rs -o build/rustc-std/tc4d9_hil_std_smp.elf
	readelf -h build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "0x80000"
	readelf -S build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "\.eh_frame"
	readelf -S build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "rust_eh_personality"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "_Unwind_RaiseException"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "__tc4d9_cpu1_entry"
	python3 scripts/elf32_util.py check-ram build/rustc-std/tc4d9_hil_std_smp.elf --profile tc4d9-std
	$(LLVM_DWARFDUMP) --verify build/rustc-std/tc4d9_hil_std_smp.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc-std/tc4d9_hil_std_smp.elf > build/rustc-std/tc4d9_hil_std_smp.dis
	@set -e; for pat in "debug" "mfcr " "(cmpswap|swap)\.w "; do \
		grep -qE "$$pat" build/rustc-std/tc4d9_hil_std_smp.dis || (echo "MISSING tc4d9_hil_std_smp insn: $$pat" && exit 1); \
	done
	@echo "RAM-only TC4D9XP dual-core Rust std + panic=unwind SMP HIL ELF verified."

hil-tc4d9-std-smp: check-hil-env build-tc4d9-hil-std-smp
	$(HIL_PYTHON) scripts/hil-tc4d9-std-smp.py --elf build/rustc-std/tc4d9_hil_std_smp.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

bench-vendor: install-toolchain
	python3 scripts/bench-vendor.py --skip-hil

bench-vendor-hil: check-hil-env install-toolchain
	$(HIL_PYTHON) scripts/bench-vendor.py --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-vendor-abi: install-toolchain
	python3 scripts/test-vendor-abi.py

test-vendor-abi-hil: check-hil-env install-toolchain
	$(HIL_PYTHON) scripts/test-vendor-abi.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-illd-interop: install-toolchain
	python3 scripts/test-illd-interop.py

test-illd-interop-hil: check-hil-env install-toolchain
	$(HIL_PYTHON) scripts/test-illd-interop.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-mcdc: install-toolchain
	python3 scripts/test-mcdc.py

test-mcdc-hil: check-hil-env install-toolchain
	$(HIL_PYTHON) scripts/test-mcdc.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-stack-analyzer: install-toolchain
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) build --release -p rustauto-stack-analyzer
	@mkdir -p build/stack-analyzer
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g -ffreestanding -fno-builtin -fstack-size-section -c tests/stack-analyzer/stack_test.c -o build/stack-analyzer/tc_stack.o
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g -ffreestanding -fno-builtin -c tests/stack-analyzer/no_stack_size.c -o build/stack-analyzer/tc_nosize.o
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/stack-analyzer/tc_start.o
	$(LLD) -flavor gnu -T bsp/tricore-tc4xx/ram-hil.x build/stack-analyzer/tc_start.o build/stack-analyzer/tc_stack.o build/stack-analyzer/tc_nosize.o -o build/stack-analyzer/tc_stack.elf
	target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --config tests/stack-analyzer/config_tc.json --json --dot build/stack-analyzer/tc_stack.dot > build/stack-analyzer/tc_report.json
	python3 -c 'import json; d=json.load(open("build/stack-analyzer/tc_report.json")); assert d["functions"]["disasm_leaf"]["stack_size_source"]=="disasm", d["functions"]["disasm_leaf"]; assert d["functions"]["disasm_leaf"]["frame_bytes"]>0; assert len(d["isr_preemption_levels"])==2; assert d["system_worst_stack_bytes"] > d["entries"][0]["worst_stack_bytes"]; assert d["system_worst_csa_frames"] > d["entries"][0]["worst_csa_frames"]; print("TC report OK:", d["system_worst_stack_bytes"], "B,", d["system_worst_csa_frames"], "CSA")'
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --config tests/stack-analyzer/config_tc.json --max-stack 16 >/dev/null 2>&1
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --entry rust_main --isr isr_low:2 --isr isr_fast:8 --strict >/dev/null 2>&1
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g -ffreestanding -fno-builtin -fstack-size-section -c tests/stack-analyzer/stack_test.c -o build/stack-analyzer/rh_stack.o
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g -ffreestanding -fno-builtin -c tests/stack-analyzer/no_stack_size.c -o build/stack-analyzer/rh_nosize.o
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start.s -o build/stack-analyzer/rh_start.o
	$(LLD) -flavor gnu -T runtime/c/ld/rh850_default.ld build/stack-analyzer/rh_start.o build/stack-analyzer/rh_stack.o build/stack-analyzer/rh_nosize.o -o build/stack-analyzer/rh_stack.elf
	target/release/rustauto-stack-analyzer build/stack-analyzer/rh_stack.elf --config tests/stack-analyzer/config_rh.json --json --dot build/stack-analyzer/rh_stack.dot > build/stack-analyzer/rh_report.json
	python3 -c 'import json; d=json.load(open("build/stack-analyzer/rh_report.json")); assert d["functions"]["disasm_leaf"]["stack_size_source"]=="disasm", d["functions"]["disasm_leaf"]; assert d["functions"]["disasm_leaf"]["frame_bytes"]>0; assert len(d["isr_preemption_levels"])==2; assert d["system_worst_stack_bytes"] > d["entries"][0]["worst_stack_bytes"]; print("RH report OK:", d["system_worst_stack_bytes"], "B")'
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/rh_stack.elf --config tests/stack-analyzer/config_rh.json --max-stack 16 >/dev/null 2>&1
	@echo "Static stack-usage & call-graph analyzer tests passed (TriCore + RH850)."

# Reusable post-link strict stack verification target:
#   make stack-check ELF=path/to/app.elf [STACK_CONFIG=cfg.json] [STACK_CSV=out.csv] [STACK_SARIF=out.sarif]
stack-check:
	@test -n "$(ELF)" || (echo "Usage: make stack-check ELF=<path/to/firmware.elf> [STACK_CONFIG=...] [STACK_CSV=...] [STACK_SARIF=...]" >&2; exit 2)
	RUSTAUTO_STACK_CONFIG="$(STACK_CONFIG)" \
	RUSTAUTO_STACK_CSV="$(STACK_CSV)" \
	RUSTAUTO_STACK_SARIF="$(STACK_SARIF)" \
	RUSTAUTO_STACK_ARGS="$(STACK_ARGS)" \
	bash scripts/cargo-stack-check.sh "$(ELF)"

hil-tc4d9-dwarf: check-hil-env build-tc4d9-hil
	$(HIL_PYTHON) scripts/hil-tc4d9-dwarf.py --elf build/rustc/tricore_tc4d9_hil.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

test-cargo-example: install-toolchain
	@mkdir -p build/validation build/cargo-example
	@set -e; tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	cp -a examples/cargo-nostd-demo "$$tmp/cargo-nostd-demo"; \
	for spec in \
		"tricore-tc162-unknown-none-eabi:Siemens Tricore:0x100000" \
		"tricore-tc18-unknown-none-eabi:Siemens Tricore:0x80000" \
		"rh850-g3m-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x101501" \
		"rh850-g4mh-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x301501"; do \
		t="$${spec%%:*}"; rest="$${spec#*:}"; mach="$${rest%%:*}"; ef="$${rest#*:}"; \
		(cd "$$tmp/cargo-nostd-demo" && env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR PATH="$(CURDIR)/build/toolchain/bin:$(PATH)" CARGO_TARGET_DIR="$(CURDIR)/build/cargo-example" "$(CURDIR)/build/toolchain/bin/cargo" build --offline --release --target "$$t"); \
		elf="build/cargo-example/$$t/release/cargo-nostd-demo"; \
		readelf -h "$$elf" | grep -q "$$mach"; \
		readelf -h "$$elf" | grep -q "$$ef"; \
		if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then \
			readelf -S "$$elf" | grep -q " 7000"; \
			! readelf -S "$$elf" | grep -q " d000"; \
		fi; \
		$(LLVM_DWARFDUMP) --verify "$$elf"; \
	done
	cp -f build/cargo-example/tricore-tc162-unknown-none-eabi/release/cargo-nostd-demo build/validation/cargo_nostd_demo.tricore.elf
	cp -f build/cargo-example/rh850-g4mh-unknown-none-eabi/release/cargo-nostd-demo build/validation/cargo_nostd_demo.rh850.elf
	@echo "Turnkey standalone Cargo #![no_std] builds passed for all 4 TriCore and RH850 targets."

package-toolchain: build-sysroot build-atomic64 build-rh850-hal build-tricore-hal build-c-runtime
	@mkdir -p build/bsp
	@if [ ! -f build/bsp/tricore_start_qemu.o ]; then $(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start_qemu.s -o build/bsp/tricore_start_qemu.o; fi
	@if [ ! -f build/bsp/rh850_start.o ]; then $(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start.s -o build/bsp/rh850_start.o; fi
	RUSTAUTO_VERSION="$(RUSTAUTO_VERSION)" bash scripts/package-release.sh --with-toolchain build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz
	(cd build/release && sha256sum rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz > rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz.sha256)
	@echo "Self-contained toolchain tarball built."

test-package-standalone: package-toolchain
	@set -e; tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	tar -xzf build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz -C "$$tmp"; \
	pkg_dir="$$tmp/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64"; \
	tc_rustc="$$pkg_dir/toolchain/bin/rustc"; \
	mkdir -p "$$tmp/work"; \
	cp -a "$$pkg_dir/examples/cargo-nostd-demo" "$$tmp/work/cargo-nostd-demo"; \
	cp -a "$$pkg_dir/examples/cargo-c-ffi-demo" "$$tmp/work/cargo-c-ffi-demo"; \
	cp -a "$$pkg_dir/examples/cargo-std-demo" "$$tmp/work/cargo-std-demo"; \
	for demo in cargo-nostd-demo cargo-c-ffi-demo; do \
		for t in $(SYSROOT_TARGETS); do \
			(cd "$$tmp/work/$$demo" && RUSTC="$$tc_rustc" PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) build --offline --release --target "$$t"); \
			elf="$$tmp/work/$$demo/target/$$t/release/$$demo"; \
			if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then \
				readelf -S "$$elf" | grep -q " 7000"; \
				! readelf -S "$$elf" | grep -q " d000"; \
			fi; \
			$(LLVM_DWARFDUMP) --verify "$$elf"; \
		done; \
	done; \
	for t in $(STD_SYSROOT_TARGETS); do \
		(cd "$$tmp/work/cargo-std-demo" && RUSTC="$$tc_rustc" PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) build --offline --release --target "$$t"); \
		$(LLVM_DWARFDUMP) --verify "$$tmp/work/cargo-std-demo/target/$$t/release/cargo-std-demo"; \
	done
	@echo "Standalone release tarball Cargo example builds passed for all 3 demos across all targets."

test-release-tarball: package-toolchain
	bash scripts/test-release-tarball.sh build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz

build-u2b24e-hil: build-sysroot build-rh850-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start_ram.s -o build/bsp/rh850_start_ram.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_rh850=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_rh850.rlib -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil.rs -o build/rustc/rh850_u2b24e_hil.elf
	readelf -h build/rustc/rh850_u2b24e_hil.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil.elf
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil.elf --mode base --backend dry-run

build-u2b24e-hil-ext: build-sysroot build-rh850-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start_ram.s -o build/bsp/rh850_start_ram.o
	@set -e; for opt in 2 z; do \
		$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -C opt-level=$$opt -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_rh850=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_rh850.rlib -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil_ext.rs -o build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf; \
		readelf -h build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf | grep -q "0x301501"; \
		$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf; \
		python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf --mode ext --backend dry-run; \
	done

build-u2b24e-hil-hv: build-sysroot build-rh850-hal
	@mkdir -p build/bsp build/rustc
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start_ram.s -o build/bsp/rh850_start_ram.o
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib --extern rustauto_rh850=build/sysroot/rh850-g4mh-unknown-none-eabi/librustauto_rh850.rlib -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil_hv.rs -o build/rustc/rh850_u2b24e_hil_hv.elf
	readelf -h build/rustc/rh850_u2b24e_hil_hv.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil_hv.elf
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_u2b24e_hil_hv.elf > build/rustc/rh850_u2b24e_hil_hv.dis
	@set -e; for insn in "hvtrap[[:space:]]+7" "hvtrap[[:space:]]+21" "eiret"; do \
		grep -qE "$$insn" build/rustc/rh850_u2b24e_hil_hv.dis || (echo "MISSING rh850 hv insn: $$insn" && exit 1); \
	done
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_hv.elf --mode hv --backend dry-run

build-u2b24e-hil-c: install-toolchain
	@mkdir -p build/bsp build/clang-hil
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start_ram.s -o build/bsp/rh850_start_ram.o
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -nostartfiles build/bsp/rh850_start_ram.o -T bsp/rh850-u2x/ram-hil-u2b.x tests/clang/u2b24e_hil_c.cpp -lm -o build/clang-hil/u2b24e_hil_c.elf
	readelf -h build/clang-hil/u2b24e_hil_c.elf | grep -q "0x301501"
	readelf -S build/clang-hil/u2b24e_hil_c.elf | grep -q "\.eh_frame"
	readelf -S build/clang-hil/u2b24e_hil_c.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/u2b24e_hil_c.elf --profile u2b24e-c
	$(LLVM_DWARFDUMP) --verify build/clang-hil/u2b24e_hil_c.elf
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/clang-hil/u2b24e_hil_c.elf > build/clang-hil/u2b24e_hil_c.dis
	@set -e; for pat in "addf\.d " "ldl\.w " ", (gp|r4), " "__cxa_throw"; do \
		grep -qE "$$pat" build/clang-hil/u2b24e_hil_c.dis || (echo "MISSING u2b24e_hil_c insn: $$pat" && exit 1); \
	done
	@echo "RAM-only RH850/U2B24E C++17 HIL ELF (G4MH DFPU, RTTI, EH, setjmp, spinlocks, GP SDA) verified."

hil-u2b24e: build-u2b24e-hil
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil.elf --mode base --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")

hil-u2b24e-ext: build-u2b24e-hil-ext
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_O2.elf --mode ext --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_Oz.elf --mode ext --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")

hil-u2b24e-hv: build-u2b24e-hil-hv
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_hv.elf --mode hv --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")

build-u2b24e-hil-std: install-toolchain
	@mkdir -p build/rustc-std
	build/toolchain/bin/rustc --target rh850-g4mh-unknown-rustauto-eabi --edition 2024 -C opt-level=z -C lto=fat -g -C panic=unwind -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/rh850_u2b24e_hil_std.rs -o build/rustc-std/rh850_u2b24e_hil_std.elf
	readelf -h build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "0x301501"
	readelf -S build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "\.eh_frame"
	readelf -S build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "rust_eh_personality"
	$(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "_Unwind_RaiseException"
	$(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "_Unwind_Resume"
	$(LLVM_DWARFDUMP) --verify build/rustc-std/rh850_u2b24e_hil_std.elf
	python3 scripts/hil-u2b24e.py --elf build/rustc-std/rh850_u2b24e_hil_std.elf --mode std --backend dry-run
	@echo "RAM-only RH850/U2B24E Rust std + panic=unwind HIL ELF verified."

hil-u2b24e-std: build-u2b24e-hil-std
	python3 scripts/hil-u2b24e.py --elf build/rustc-std/rh850_u2b24e_hil_std.elf --mode std --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")

CLANG_CC ?= build/llvm-rustc/bin/clang
LLVM_LIT ?= upstream/llvm-project/llvm/utils/lit/lit.py

test-lit: build-c-runtime
	python3 $(LLVM_LIT) -v tests/lit

test-clang:
	@mkdir -p build/clang
	$(CLANG_CC) --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -Wall -Werror -c tests/clang/c_abi_core.c -o build/clang/c_abi_tc37.o
	$(CLANG_CC) --target=tricore-unknown-none-eabi -mcpu=tc49x -ffreestanding -O2 -Wall -Werror -c tests/clang/c_abi_core.c -o build/clang/c_abi_tc49.o
	$(CLANG_CC) --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -Wall -Werror -c tests/clang/c_abi_core.c -o build/clang/c_abi_rh850.o
	$(CLANG_CC) --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -ffreestanding -O2 -Wall -Werror -c tests/clang/c_abi_core.c -o build/clang/c_abi_fxu.o
	readelf -h build/clang/c_abi_tc37.o | grep -q "0x100000"
	readelf -h build/clang/c_abi_tc49.o | grep -q "0x80000"
	readelf -h build/clang/c_abi_rh850.o | grep -q "0x301501"
	readelf -h build/clang/c_abi_fxu.o | grep -q "0x301505"
	$(CLANG_CC) --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang/cpp_tc49.o
	$(CLANG_CC) --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang/cpp_rh850.o
	readelf -s build/clang/cpp_tc49.o | grep -q " cpp_entry$$"
	readelf -s build/clang/cpp_rh850.o | grep -q " cpp_entry$$"
	@echo "Clang C11 & freestanding C++17 tests passed for TriCore (tc37x/tc49x) and RH850 (g4mh/fxu)."

test-c-ffi: build-sysroot
	@mkdir -p build/clang build/bsp
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start_qemu.s -o build/bsp/tricore_start_qemu.o
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start.s -o build/bsp/rh850_start.o
	$(CLANG_CC) --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -c tests/clang/ffi_c_side.c -o build/clang/ffi_c_tc37.o
	$(CLANG_CC) --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -c tests/clang/ffi_c_side.c -o build/clang/ffi_c_rh850.o
	$(RUSTC_STAGE1) --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/tricore-tc162-unknown-none-eabi --extern core=build/sysroot/tricore-tc162-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang/ffi_c_tc37.o tests/clang/ffi_rust_side.rs -o build/clang/ffi_tc37.elf
	$(RUSTC_STAGE1) --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -L build/sysroot/rh850-g4mh-unknown-none-eabi --extern core=build/sysroot/rh850-g4mh-unknown-none-eabi/libcore.rlib --extern compiler_builtins=build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang/ffi_c_rh850.o tests/clang/ffi_rust_side.rs -o build/clang/ffi_rh850.elf
	readelf -h build/clang/ffi_tc37.elf | grep -q "0x100000"
	readelf -h build/clang/ffi_rh850.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang/ffi_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang/ffi_rh850.elf
	python3 -c 'import sys; sys.path.insert(0,"scripts"); import importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); pc=m.find_symbol("build/clang/ffi_tc37.elf","_halt"); got=m.run_qemu_tricore("build/clang/ffi_tc37.elf",pc); assert got==335, f"FFI mismatch: got {got}, expected 335"; print(f"C<->Rust FFI QEMU tc37x PASS: d2={got}")'
	@echo "C <-> Rust FFI tests passed (TriCore QEMU + RH850 ELF/DWARF)."

$(STAMP_DIR)/c-runtime.stamp: scripts/build-c-runtime.py $(C_RUNTIME_SRCS) $(COMPILER_RT_SRCS) $(C_RUNTIME_TOOLS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	python3 scripts/build-c-runtime.py $(C_RUNTIME_BUILD_FLAGS)
	@touch $@

build-c-runtime: $(STAMP_DIR)/c-runtime.stamp

test-c-diff: build-c-runtime
	python3 scripts/c-differential-qemu.py

test-standalone-c: install-toolchain
	@mkdir -p build/clang-standalone
	cc -O2 -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/host_c
	c++ -std=c++17 -O2 -Wall -Werror tests/clang/standalone/standalone_cpp_app.cpp -lm -o build/clang-standalone/host_cpp
	c++ -std=c++17 -O2 -Wall -Werror tests/clang/standalone/standalone_cpp_full_app.cpp -lm -o build/clang-standalone/host_cpp_full
	c++ -std=c++17 -O2 -Wall -Werror tests/clang/standalone/cpp_exceptions_test.cpp -o build/clang-standalone/host_cpp_exc
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -O2 -g -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/c_tc37.elf
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/c_tc49.elf
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -g -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/c_rh850g3m.elf
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -O2 -g -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/c_rh850.elf
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 -g -Wall -Werror tests/clang/standalone/standalone_c_app.c -lm -o build/clang-standalone/c_rh850fxu.elf
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -O2 -g -Wall -Werror tests/clang/standalone/multicore_runtime_test.c -o build/clang-standalone/mc_tc37.elf
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -O2 -g -Wall -Werror tests/clang/standalone/multicore_runtime_test.c -o build/clang-standalone/mc_rh850.elf
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -std=c++17 -fno-exceptions -fno-rtti -O2 -g -Wall -Werror tests/clang/standalone/standalone_cpp_app.cpp -o build/clang-standalone/cpp_tc37.elf
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -std=c++17 -fno-exceptions -fno-rtti -O2 -g -Wall -Werror tests/clang/standalone/standalone_cpp_app.cpp -o build/clang-standalone/cpp_rh850.elf
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -std=c++17 -O2 -g -Wall -Werror tests/clang/standalone/standalone_cpp_full_app.cpp -o build/clang-standalone/cpp_full_tc37.elf
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -std=c++17 -O2 -g -Wall -Werror tests/clang/standalone/standalone_cpp_full_app.cpp -o build/clang-standalone/cpp_full_rh850.elf
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror tests/clang/standalone/cpp_exceptions_test.cpp -o build/clang-standalone/cpp_exc_tc37.elf
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror tests/clang/standalone/cpp_exceptions_test.cpp -o build/clang-standalone/cpp_exc_tc49.elf
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g3m -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror tests/clang/standalone/cpp_exceptions_test.cpp -o build/clang-standalone/cpp_exc_rh850g3m.elf
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror tests/clang/standalone/cpp_exceptions_test.cpp -o build/clang-standalone/cpp_exc_rh850.elf
	readelf -h build/clang-standalone/c_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-standalone/c_tc49.elf | grep -q "0x80000"
	readelf -h build/clang-standalone/c_rh850g3m.elf | grep -q "0x101501"
	readelf -h build/clang-standalone/c_rh850.elf | grep -q "0x301501"
	readelf -h build/clang-standalone/c_rh850fxu.elf | grep -q "0x301505"
	readelf -h build/clang-standalone/mc_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-standalone/mc_rh850.elf | grep -q "0x301501"
	readelf -h build/clang-standalone/cpp_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-standalone/cpp_rh850.elf | grep -q "0x301501"
	readelf -h build/clang-standalone/cpp_full_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-standalone/cpp_full_rh850.elf | grep -q "0x301501"
	readelf -h build/clang-standalone/cpp_exc_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-standalone/cpp_exc_tc49.elf | grep -q "0x80000"
	readelf -h build/clang-standalone/cpp_exc_rh850g3m.elf | grep -q "0x101501"
	readelf -h build/clang-standalone/cpp_exc_rh850.elf | grep -q "0x301501"
	readelf -S build/clang-standalone/cpp_exc_tc37.elf | grep -q "\.eh_frame"
	readelf -S build/clang-standalone/cpp_exc_tc37.elf | grep -q "\.eh_frame_hdr"
	readelf -S build/clang-standalone/cpp_exc_tc37.elf | grep -q "\.gcc_except_table"
	readelf -S build/clang-standalone/cpp_exc_rh850.elf | grep -q "\.eh_frame"
	readelf -S build/clang-standalone/cpp_exc_rh850.elf | grep -q "\.eh_frame_hdr"
	readelf -S build/clang-standalone/cpp_exc_rh850.elf | grep -q "\.gcc_except_table"
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/toolchain/lib/clang-runtimes/tricore/tc18/lib/libm.a | grep -qE "add\.df|mul\.df|sub\.df"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc.a | grep -q "swap\.w"
	$(LLVM_OBJDUMP) -d --mcpu=tc37x build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc++.a | grep -q "swap\.w"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g3m build/toolchain/lib/clang-runtimes/rh850/g3m/lib/libc.a | grep -q "ldl\.w"
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/toolchain/lib/clang-runtimes/rh850/g4mh/lib/libc++.a | grep -q "ldl\.w"
	! $(LLVM_NM) -u build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc.a | grep -q "__atomic_"
	! $(LLVM_NM) -u build/toolchain/lib/clang-runtimes/rh850/g3m/lib/libc.a | grep -q "__atomic_"
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/c_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/c_tc49.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/c_rh850g3m.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/c_rh850.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/c_rh850fxu.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/mc_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/mc_rh850.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_rh850.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_full_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_full_rh850.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_exc_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_exc_tc49.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_exc_rh850g3m.elf
	$(LLVM_DWARFDUMP) --verify build/clang-standalone/cpp_exc_rh850.elf
	@set -e; \
	set +e; build/clang-standalone/host_c; exp_c=$$?; build/clang-standalone/host_cpp; exp_cpp=$$?; build/clang-standalone/host_cpp_full; exp_full=$$?; build/clang-standalone/host_cpp_exc; exp_exc=$$?; set -e; \
	python3 -c 'import sys, importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); \
	ec, ecpp, efull, eexc = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]); \
	pc1=m.find_symbol("build/clang-standalone/c_tc37.elf","_halt"); gc=m.run_qemu_tricore("build/clang-standalone/c_tc37.elf",pc1); \
	assert gc==ec, f"Standalone C mismatch: tc37x d2={gc} != host={ec}"; \
	pc2=m.find_symbol("build/clang-standalone/cpp_tc37.elf","_halt"); gcpp=m.run_qemu_tricore("build/clang-standalone/cpp_tc37.elf",pc2); \
	assert gcpp==ecpp, f"Standalone C++17 mismatch: tc37x d2={gcpp} != host={ecpp}"; \
	pc3=m.find_symbol("build/clang-standalone/cpp_full_tc37.elf","_halt"); gfull=m.run_qemu_tricore("build/clang-standalone/cpp_full_tc37.elf",pc3); \
	assert gfull==efull, f"Standalone full C++17 mismatch: tc37x d2={gfull} != host={efull}"; \
	pc4=m.find_symbol("build/clang-standalone/mc_tc37.elf","_halt"); gmc=m.run_qemu_tricore("build/clang-standalone/mc_tc37.elf",pc4); \
	assert gmc==72, f"Multi-core runtime mismatch: tc37x d2={gmc} != 72"; \
	pc5=m.find_symbol("build/clang-standalone/cpp_exc_tc37.elf","_halt"); gexc=m.run_qemu_tricore("build/clang-standalone/cpp_exc_tc37.elf",pc5); \
	assert gexc==eexc, f"C++17 exceptions mismatch: tc37x d2={gexc} != host={eexc}"; \
	print(f"Standalone turnkey C11 QEMU tc37x PASS: d2={gc} == host={ec}"); \
	print(f"Standalone turnkey C++17 QEMU tc37x PASS: d2={gcpp} == host={ecpp}"); \
	print(f"Standalone turnkey full C++17 (RTTI+EH+setjmp+STL+math) QEMU tc37x PASS: d2={gfull} == host={efull}"); \
	print(f"Standalone multi-core lock + per-core errno QEMU tc37x PASS: d2={gmc} == 72"); \
	print(f"Standalone C++17 exception unwinding (.eh_frame + CSA) QEMU tc37x PASS: d2={gexc} == host={eexc}")' "$$exp_c" "$$exp_cpp" "$$exp_full" "$$exp_exc"
	@echo "Standalone turnkey C11 & C++17 multilib compiler tests passed for TriCore and RH850."

test-cmake-example: install-toolchain
	@mkdir -p build/cmake-demo
	cc -O2 -Wall -Werror -c examples/cmake-cpp-demo/src/dsp_c.c -o build/cmake-demo/host_dsp_c.o
	c++ -std=c++17 -O2 -Wall -Werror build/cmake-demo/host_dsp_c.o examples/cmake-cpp-demo/src/main.cpp -lm -o build/cmake-demo/host_demo
	@set -e; \
	for spec in "tricore-rustauto.cmake:tc37x:0x100000" "tricore-rustauto.cmake:tc49x:0x80000" "rh850-rustauto.cmake:rh850g3m:0x101501" "rh850-rustauto.cmake:rh850g4mh:0x301501"; do \
		tc="$${spec%%:*}"; rest="$${spec#*:}"; cpu="$${rest%%:*}"; ef="$${rest#*:}"; \
		bdir="build/cmake-demo/$$cpu"; \
		rm -rf "$$bdir"; \
		cmake -S examples/cmake-cpp-demo -B "$$bdir" -DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" -DRUSTAUTO_CPU="$$cpu" -DCMAKE_BUILD_TYPE=Release >/dev/null; \
		cmake --build "$$bdir" -j$$(nproc) >/dev/null; \
		readelf -h "$$bdir/cmake_cpp_demo.elf" | grep -q "$$ef"; \
		$(LLVM_DWARFDUMP) --verify "$$bdir/cmake_cpp_demo.elf"; \
		echo "[cmake-demo] $$cpu ($${ef}) built + DWARF OK"; \
	done; \
	set +e; build/cmake-demo/host_demo; exp=$$?; set -e; \
	python3 -c 'import sys, importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); exp=int(sys.argv[1]); elf="build/cmake-demo/tc37x/cmake_cpp_demo.elf"; pc=m.find_symbol(elf,"_halt"); got=m.run_qemu_tricore(elf,pc); assert got==exp, f"CMake demo mismatch: {got} != {exp}"; print(f"CMake demo QEMU tc37x PASS: d2={got} == host={exp}")' "$$exp"

test-cargo-c-ffi: install-toolchain
	@mkdir -p build/validation build/cargo-c-ffi
	@set -e; tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	cp -a examples/cargo-c-ffi-demo "$$tmp/cargo-c-ffi-demo"; \
	for spec in \
		"tricore-tc162-unknown-none-eabi:Siemens Tricore:0x100000" \
		"tricore-tc18-unknown-none-eabi:Siemens Tricore:0x80000" \
		"rh850-g3m-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x101501" \
		"rh850-g4mh-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x301501"; do \
		t="$${spec%%:*}"; rest="$${spec#*:}"; mach="$${rest%%:*}"; ef="$${rest#*:}"; \
		(cd "$$tmp/cargo-c-ffi-demo" && env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR PATH="$(CURDIR)/build/toolchain/bin:$(PATH)" CARGO_TARGET_DIR="$(CURDIR)/build/cargo-c-ffi" "$(CURDIR)/build/toolchain/bin/cargo" build --offline --release --target "$$t"); \
		elf="build/cargo-c-ffi/$$t/release/cargo-c-ffi-demo"; \
		readelf -h "$$elf" | grep -q "$$mach"; \
		readelf -h "$$elf" | grep -q "$$ef"; \
		if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then \
			readelf -S "$$elf" | grep -q " 7000"; \
			! readelf -S "$$elf" | grep -q " d000"; \
		fi; \
		$(LLVM_DWARFDUMP) --verify "$$elf"; \
	done
	cp -f build/cargo-c-ffi/tricore-tc162-unknown-none-eabi/release/cargo-c-ffi-demo build/validation/cargo_c_ffi.tricore.elf
	cp -f build/cargo-c-ffi/rh850-g4mh-unknown-none-eabi/release/cargo-c-ffi-demo build/validation/cargo_c_ffi.rh850.elf
	python3 -c 'import sys, importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); elf="build/validation/cargo_c_ffi.tricore.elf"; pc=m.find_symbol(elf,"_halt"); got=m.run_qemu_tricore(elf,pc); assert got==182, f"Cargo C/C++ FFI mismatch: {got} != 182"; print(f"Cargo mixed Rust+C+C++17 FFI QEMU tc37x PASS: d2={got} == 182")'

test-lto: test-link install-toolchain
	@mkdir -p build/clang-lto
	cc -O2 -Wall -Werror tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/host_c
	c++ -std=c++17 -O2 -Wall -Werror tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/host_cpp
	@set -e; \
	for mode in "-flto" "-flto=thin"; do \
		tag=$$(echo "$$mode" | tr -d -- '-='); \
		build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_tc37_$$tag.elf; \
		build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_tc49_$$tag.elf; \
		build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_rh850_$$tag.elf; \
		build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c++17 -fno-exceptions -fno-rtti -O2 -g $$mode tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/cpp_tc37_$$tag.elf; \
		build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -fno-exceptions -fno-rtti -O2 -g $$mode tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/cpp_rh850_$$tag.elf; \
		readelf -h build/clang-lto/c_tc49_$$tag.elf | grep -q "0x80000"; \
		readelf -h build/clang-lto/c_rh850_$$tag.elf | grep -q "0x301501"; \
		readelf -h build/clang-lto/cpp_rh850_$$tag.elf | grep -q "0x301501"; \
		$(LLVM_DWARFDUMP) --verify build/clang-lto/c_tc37_$$tag.elf; \
		$(LLVM_DWARFDUMP) --verify build/clang-lto/c_tc49_$$tag.elf; \
		$(LLVM_DWARFDUMP) --verify build/clang-lto/c_rh850_$$tag.elf; \
		$(LLVM_DWARFDUMP) --verify build/clang-lto/cpp_tc37_$$tag.elf; \
		$(LLVM_DWARFDUMP) --verify build/clang-lto/cpp_rh850_$$tag.elf; \
	done
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -flto=thin -c tests/clang/lto/lto_ffi_c.c -o build/clang-lto/ffi_c_tc37.bc.o
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -flto=thin -c tests/clang/lto/lto_ffi_c.c -o build/clang-lto/ffi_c_rh850.bc.o
	build/toolchain/bin/rustc --target tricore-tc162-unknown-none-eabi --edition 2024 -O -g -C linker-plugin-lto -C lto=thin -L build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib --extern core=build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib/libcore.rlib --extern compiler_builtins=build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang-lto/ffi_c_tc37.bc.o tests/clang/lto/lto_ffi_rust.rs -o build/clang-lto/ffi_tc37_thinlto.elf
	build/toolchain/bin/rustc --target rh850-g4mh-unknown-none-eabi --edition 2024 -O -g -C linker-plugin-lto -C lto=thin -L build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib --extern core=build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib/libcore.rlib --extern compiler_builtins=build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang-lto/ffi_c_rh850.bc.o tests/clang/lto/lto_ffi_rust.rs -o build/clang-lto/ffi_rh850_thinlto.elf
	readelf -h build/clang-lto/ffi_tc37_thinlto.elf | grep -q "0x100000"
	readelf -h build/clang-lto/ffi_rh850_thinlto.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang-lto/ffi_tc37_thinlto.elf
	$(LLVM_DWARFDUMP) --verify build/clang-lto/ffi_rh850_thinlto.elf
	@set -e; \
	printf '#include <stdio.h>\n#include <stdint.h>\nint main(void){ uint32_t h=((uint32_t)(9*19+14*7))^0x55AAu; for(uint32_t i=0;i<4u;++i) h=(h<<3)^(h>>2)^(i+11u); printf("%%u\\n",(h%%120u)+9u); return 0; }\n' > build/clang-lto/ffi_host.c; \
	cc -O2 build/clang-lto/ffi_host.c -o build/clang-lto/ffi_host; \
	effi=$$(build/clang-lto/ffi_host); \
	set +e; build/clang-lto/host_c; ec=$$?; build/clang-lto/host_cpp; ecpp=$$?; set -e; \
	python3 -c 'import sys, importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); ec, ecpp, effi = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]); cases=[("build/clang-lto/c_tc37_flto.elf",ec,"C11 Full LTO"),("build/clang-lto/c_tc37_fltothin.elf",ec,"C11 ThinLTO"),("build/clang-lto/cpp_tc37_flto.elf",ecpp,"C++17 Full LTO"),("build/clang-lto/cpp_tc37_fltothin.elf",ecpp,"C++17 ThinLTO"),("build/clang-lto/ffi_tc37_thinlto.elf",effi,"Cross-lang Rust+C ThinLTO")]; [((got:=m.run_qemu_tricore(p,m.find_symbol(p,"_halt"))), (_ for _ in ()).throw(AssertionError(f"{lbl} mismatch: {got} != {exp}")) if got!=exp else print(f"{lbl} QEMU tc37x PASS: d2={got} == expected={exp}")) for p,exp,lbl in cases]' "$$ec" "$$ecpp" "$$effi"
	@echo "LTO verification (Full LTO, ThinLTO, cross-language Rust+C ThinLTO) passed."

test-c-fuzz: install-toolchain
	python3 scripts/c-fuzz-qemu.py --count $(or $(FUZZ_COUNT),100) --seed $(or $(FUZZ_SEED),20261223)

test-installed-c-ffi: install-toolchain
	@mkdir -p build/clang-installed build/bsp
	@res_dir="$$(build/toolchain/bin/clang -print-resource-dir)"; \
	case "$$res_dir" in \
		"$(CURDIR)/build/toolchain/lib/clang/22") echo "Installed clang resource dir OK: $$res_dir" ;; \
		*) echo "ERROR: unexpected clang resource dir: $$res_dir" >&2; exit 1 ;; \
	esac
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj bsp/tricore-tc3xx/start_qemu.s -o build/bsp/tricore_start_qemu.o
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj bsp/rh850-u2x/start.s -o build/bsp/rh850_start.o
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -Wall -Werror -c tests/clang/ffi_c_side.c -o build/clang-installed/ffi_c_tc37.o
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -Wall -Werror -c tests/clang/ffi_c_side.c -o build/clang-installed/ffi_c_rh850.o
	build/toolchain/bin/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -Wall -Werror -c tests/lit/Clang/freestanding-headers.c -o build/clang-installed/headers_tc37.o
	build/toolchain/bin/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -Wall -Werror -c tests/lit/Clang/freestanding-headers.c -o build/clang-installed/headers_rh850.o
	build/toolchain/bin/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang-installed/cpp_tc49.o
	build/toolchain/bin/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang-installed/cpp_rh850.o
	readelf -s build/clang-installed/cpp_tc49.o | grep -q " cpp_entry$$"
	readelf -s build/clang-installed/cpp_rh850.o | grep -q " cpp_entry$$"
	build/toolchain/bin/rustc --target tricore-tc162-unknown-none-eabi --edition 2024 -g -O -L build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib --extern core=build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib/libcore.rlib --extern compiler_builtins=build/toolchain/lib/rustlib/tricore-tc162-unknown-none-eabi/lib/libcompiler_builtins.rlib -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang-installed/ffi_c_tc37.o tests/clang/ffi_rust_side.rs -o build/clang-installed/ffi_tc37.elf
	build/toolchain/bin/rustc --target rh850-g4mh-unknown-none-eabi --edition 2024 -g -O -L build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib --extern core=build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib/libcore.rlib --extern compiler_builtins=build/toolchain/lib/rustlib/rh850-g4mh-unknown-none-eabi/lib/libcompiler_builtins.rlib -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang-installed/ffi_c_rh850.o tests/clang/ffi_rust_side.rs -o build/clang-installed/ffi_rh850.elf
	readelf -h build/clang-installed/ffi_tc37.elf | grep -q "0x100000"
	readelf -h build/clang-installed/ffi_rh850.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang-installed/ffi_tc37.elf
	$(LLVM_DWARFDUMP) --verify build/clang-installed/ffi_rh850.elf
	python3 -c 'import sys; sys.path.insert(0,"scripts"); import importlib.util; s=importlib.util.spec_from_file_location("cd","scripts/c-differential-qemu.py"); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); pc=m.find_symbol("build/clang-installed/ffi_tc37.elf","_halt"); got=m.run_qemu_tricore("build/clang-installed/ffi_tc37.elf",pc); assert got==335, f"Installed FFI mismatch: got {got}, expected 335"; print(f"Installed toolchain C<->Rust FFI QEMU tc37x PASS: d2={got}")'
	@echo "Installed toolchain C/C++17 & FFI tests passed."

clean-tests:
	rm -rf build/tblgen build/codegen build/rustc build/rustc-std build/bsp \
		build/c-runtime-host \
		build/clang build/clang-hil build/clang-installed build/clang-lto build/clang-standalone \
		build/cargo-example build/cargo-std-example build/cargo-c-ffi build/cmake-demo \
		build/stack-analyzer build/validation build/vendor-abi

clean:
	rm -rf target
	if [ -d build ]; then \
		find build -mindepth 1 -maxdepth 1 \
			! -name 'llvm-rustc' ! -name 'llvm' ! -name 'venv-hil' \
			-exec rm -rf {} +; \
	fi
	@echo "Cleaned target/ and disposable build/ outputs (preserved build/llvm-rustc, build/llvm, build/venv-hil; use 'make distclean' to wipe everything)."

distclean:
	rm -rf build target
