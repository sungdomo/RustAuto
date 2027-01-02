# Shared toolchain variables, target lists, Make macros, and BSP startup objects.

# Prevent GNU Make 4.3 pipe-based jobserver FDs (closed in non-'+' recipes and Python
# subprocesses) from triggering rustc/cargo EBADF warnings via MAKEFLAGS/MFLAGS while
# preserving MAKEFLAGS propagation (e.g., -n dry-runs and -j) into recursive $(MAKE).
export CARGO_MAKEFLAGS :=

HOST_CC ?= $(shell command -v clang 2>/dev/null || command -v cc 2>/dev/null || echo cc)
HOST_CXX ?= $(shell command -v clang++ 2>/dev/null || command -v c++ 2>/dev/null || echo c++)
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
CLANG_CC ?= build/llvm-rustc/bin/clang
LLVM_LIT ?= upstream/llvm-project/llvm/utils/lit/lit.py
TOOLCHAIN_BIN ?= build/toolchain/bin
RUSTAUTO_VERSION ?= 0.4.0

HIL_PYTHON ?= build/venv-hil/bin/python
WINIDEA_WORKSPACE ?= $(HOME)/Documents/RustAuto.xjrf
HIL_ARGS ?= --reset-halt
RH850_HIL_BACKEND ?= dry-run
RH850_WINIDEA_WS ?=
FUZZ_COUNT ?= 100
FUZZ_SEED ?= 20261223
RUST_FUZZ_COUNT ?= 30
RUST_FUZZ_SEED ?= 20261230
RUSTLANTIS_BIN ?=
QUAL_JOBS ?=
QUAL_JOBS_FLAG = $(if $(strip $(QUAL_JOBS)),--jobs $(strip $(QUAL_JOBS)),)
QUAL_WORKERS_FLAG = $(if $(strip $(QUAL_JOBS)),--workers $(strip $(QUAL_JOBS)),)
ELF ?=
STACK_CONFIG ?=
STACK_CSV ?=
STACK_SARIF ?=
STACK_ARGS ?=

SYSROOT_TARGETS := \
	tricore-tc162-unknown-none-eabi \
	tricore-tc18-unknown-none-eabi \
	rh850-g3m-unknown-none-eabi \
	rh850-g4mh-unknown-none-eabi \
	rh850-g3m-unknown-none-ccrh \
	rh850-g4mh-unknown-none-ccrh
TRICORE_TARGETS := tricore-tc162-unknown-none-eabi tricore-tc18-unknown-none-eabi
RH850_TARGETS := \
	rh850-g3m-unknown-none-eabi \
	rh850-g4mh-unknown-none-eabi \
	rh850-g3m-unknown-none-ccrh \
	rh850-g4mh-unknown-none-ccrh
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
BSP_COMMON_SRCS := $(shell find bsp/common -type f 2>/dev/null)
C_RUNTIME_SRCS := $(shell find runtime/c -type f 2>/dev/null) $(BSP_COMMON_SRCS)
COMPILER_RT_SRCS := $(if $(wildcard upstream/llvm-project/compiler-rt/lib/builtins),$(shell find upstream/llvm-project/compiler-rt/lib/builtins -maxdepth 1 -type f 2>/dev/null))
C_RUNTIME_TOOLS := build/llvm-rustc/bin/clang build/llvm-rustc/bin/clang++ build/llvm-rustc/bin/llvm-mc build/llvm-rustc/bin/llvm-ar
SAFETY_TOOLS_SRCS := Cargo.toml Cargo.lock \
	bsp/common/gdb/python_loader_and_connect.gdb.in \
	bsp/common/ld/targets.json \
	bsp/rh850-u2x/memory.x \
	crates/rustauto-targets/Cargo.toml \
	crates/rustauto-stack-analyzer/Cargo.toml \
	crates/cargo-rustauto-cov/Cargo.toml \
	crates/cargo-rustauto-new/Cargo.toml \
	crates/rustauto-qemu-runner/Cargo.toml \
	crates/rustauto-image/Cargo.toml \
	crates/rustauto-size/Cargo.toml \
	crates/rustauto-prof/Cargo.toml \
	crates/rustauto-a2l/Cargo.toml \
	crates/rustauto-elf/Cargo.toml \
	crates/rustauto-bmhd/Cargo.toml \
	crates/rustauto-capture/Cargo.toml \
	$(shell find crates/rustauto-targets/src crates/rustauto-stack-analyzer/src crates/cargo-rustauto-cov/src crates/cargo-rustauto-new/src crates/rustauto-qemu-runner/src crates/rustauto-image/src crates/rustauto-size/src crates/rustauto-prof/src crates/rustauto-elf/src crates/rustauto-bmhd/src crates/rustauto-capture/src crates/rustauto-a2l/src -type f 2>/dev/null)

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

TBLGEN_MODES := -gen-register-info -gen-callingconv -gen-instr-info -gen-subtarget \
	-gen-asm-writer -gen-emitter -gen-dag-isel

TARGET_SPECS := \
	"tricore-tc162-unknown-none-eabi:Siemens Tricore:0x100000" \
	"tricore-tc18-unknown-none-eabi:Siemens Tricore:0x80000" \
	"rh850-g3m-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x101501" \
	"rh850-g4mh-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x301501" \
	"rh850-g3m-unknown-none-ccrh:Renesas V850 (using RH850 ABI):0x101501" \
	"rh850-g4mh-unknown-none-ccrh:Renesas V850 (using RH850 ABI):0x301501"

STD_TARGET_SPECS := \
	"tricore-tc162-unknown-rustauto-eabi:Siemens Tricore:0x100000" \
	"tricore-tc18-unknown-rustauto-eabi:Siemens Tricore:0x80000" \
	"rh850-g3m-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x101501" \
	"rh850-g4mh-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x301501"

# Reusable compiler and verification macros.
RUSTC_NOSTD = $(RUSTC_STAGE1) --target $(1) --edition 2024 -L build/sysroot/$(1) \
	--extern core=build/sysroot/$(1)/libcore.rlib \
	--extern compiler_builtins=build/sysroot/$(1)/libcompiler_builtins.rlib
RUSTC_NOSTD_ALLOC = $(call RUSTC_NOSTD,$(1)) --extern alloc=build/sysroot/$(1)/liballoc.rlib
RUSTC_NOSTD_HAL = $(call RUSTC_NOSTD,$(1)) --extern $(2)=build/sysroot/$(1)/lib$(2).rlib
RUSTC_TC = $(TOOLCHAIN_BIN)/rustc --target $(1) --edition 2024
RUSTC_TC_NOSTD = $(call RUSTC_TC,$(1)) -L build/toolchain/lib/rustlib/$(1)/lib \
	--extern core=build/toolchain/lib/rustlib/$(1)/lib/libcore.rlib \
	--extern compiler_builtins=build/toolchain/lib/rustlib/$(1)/lib/libcompiler_builtins.rlib
STD_LINK_ARGS = -C link-arg=-Tdefault.ld -C link-arg=-z \
	-C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff

COMMA := ,
define CHECK_DISASM
	@set -e; for pat in $(3); do \
		grep -qE "$$pat" $(1) || (echo "MISSING $(2) insn: $$pat" >&2 && exit 1); \
	done
endef

define CHECK_ELF_MACHINE
	@case "$(1)" in \
		tricore-*) expected="Siemens Tricore" ;; \
		rh850-*) expected="Renesas V850 (using RH850 ABI)" ;; \
	esac; \
	readelf -h $(2) 2>/dev/null | grep -q "$$expected" || (rm -f $(2); echo "ERROR: unexpected ELF machine in $(2)" >&2; exit 1)
endef

# Stage-1 rust-lld staging (required by rustc linking outside test-link).
STAGE1_RUST_LLD := upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld
$(STAGE1_RUST_LLD): $(LLD)
	@mkdir -p $(@D)
	cp -f $< $@

# Shared BSP startup objects (built once on demand).
build/bsp/tricore_start_qemu.o: bsp/tricore-tc3xx/start_qemu.s bsp/common/tricore_startup.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -I . -I bsp/common -filetype=obj $< -o $@

build/bsp/tricore_tc3xx_start.o: bsp/tricore-tc3xx/start.s bsp/common/tricore_startup.inc bsp/common/tricore_traptab.inc bsp/common/tricore_inttab.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc37x -I . -I bsp/common -filetype=obj $< -o $@

build/bsp/tricore_tc4xx_start.o: bsp/tricore-tc4xx/start.s bsp/common/tricore_startup.inc bsp/common/tricore_traptab.inc bsp/common/tricore_inttab.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -I . -I bsp/common -filetype=obj $< -o $@

build/bsp/tricore_tc4xx_start_ram.o: bsp/tricore-tc4xx/start_ram.s bsp/common/tricore_startup.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc4dx -I . -I bsp/common -filetype=obj $< -o $@

build/bsp/rh850_start.o: bsp/rh850-u2x/start.s bsp/common/rh850_vectors.inc bsp/common/rh850_startup.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -I . -I bsp/common -filetype=obj $< -o $@

build/bsp/rh850_start_ram.o: bsp/rh850-u2x/start_ram.s bsp/common/rh850_vectors.inc
	@mkdir -p $(@D)
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -I . -I bsp/common -filetype=obj $< -o $@
