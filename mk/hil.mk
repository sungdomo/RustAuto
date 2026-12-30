##@ Hardware-in-the-Loop (HIL)

.PHONY: check-hil-env \
	build-tc4d9-hil hil-tc4d9 build-tc4d9-hil-ext hil-tc4d9-ext build-tc4d9-hil-hv hil-tc4d9-hv \
	build-tc4d9-hil-c hil-tc4d9-c build-tc4d9-hil-smp hil-tc4d9-smp \
	build-tc4d9-hil-std hil-tc4d9-std build-tc4d9-hil-std-smp hil-tc4d9-std-smp hil-tc4d9-dwarf \
	build-u2b24e-hil hil-u2b24e build-u2b24e-hil-ext hil-u2b24e-ext build-u2b24e-hil-hv hil-u2b24e-hv \
	build-u2b24e-hil-c build-u2b24e-hil-std hil-u2b24e-std

RH850_HIL_FLAGS = --backend $(or $(RH850_HIL_BACKEND),dry-run) $(if $(RH850_WINIDEA_WS),--workspace "$(RH850_WINIDEA_WS)")

check-hil-env: ## Verify HIL_PYTHON and WINIDEA_WORKSPACE exist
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

# --- AURIX TC4D9XP (TriCore TC1.8) ---
build-tc4d9-hil: build-sysroot build-tricore-hal build/bsp/tricore_tc4xx_start_ram.o ## Build TC4D9XP RAM-only HIL ELF
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD_HAL,tricore-tc18-unknown-none-eabi,rustauto_tricore) -g -O -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil.rs -o build/rustc/tricore_tc4d9_hil.elf
	readelf -h build/rustc/tricore_tc4d9_hil.elf | grep -q "EXEC (Executable file)" && readelf -h build/rustc/tricore_tc4d9_hil.elf | grep -q "Siemens Tricore"
	python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc/tricore_tc4d9_hil.elf > build/rustc/tricore_tc4d9_hil.dis
	$(call CHECK_DISASM,build/rustc/tricore_tc4d9_hil.dis,tc4d9 hil,"mul\.f " "add\.df " "div64 " "add\.h " "mfcr " "lsync")
	! readelf -s build/rustc/tricore_tc4d9_hil.elf | grep -qE " __(div|udiv|mod|umod)di3$$"
	@echo "RAM-only TC4D9XP HIL ELF verified (zero PFLASH segments)."

hil-tc4d9: check-hil-env build-tc4d9-hil ## Run TC4D9XP base HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9.py --elf build/rustc/tricore_tc4d9_hil.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-ext: build-sysroot build-tricore-hal build/bsp/tricore_tc4xx_start_ram.o ## Build TC4D9XP extended HIL ELFs (-O2, -Oz)
	@mkdir -p build/rustc
	@set -e; for opt in 2 z; do \
		$(call RUSTC_NOSTD_HAL,tricore-tc18-unknown-none-eabi,rustauto_tricore) -g -C opt-level=$$opt -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil_ext.rs -o build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf; \
		readelf -h build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf | grep -q "0x80000"; \
		python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf --profile tc4d9; \
		$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil_ext_O$$opt.elf; \
	done
	@echo "RAM-only TC4D9XP extended HIL ELFs (-O2, -Oz) verified."

hil-tc4d9-ext: check-hil-env build-tc4d9-hil-ext ## Run TC4D9XP extended HIL tests
	$(HIL_PYTHON) scripts/hil-tc4d9-ext.py --elf build/rustc/tricore_tc4d9_hil_ext_O2.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)
	$(HIL_PYTHON) scripts/hil-tc4d9-ext.py --elf build/rustc/tricore_tc4d9_hil_ext_Oz.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-hv: build-sysroot build-tricore-hal build/bsp/tricore_tc4xx_start_ram.o ## Build TC4D9XP +hv HIL ELF
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD_HAL,tricore-tc18-unknown-none-eabi,rustauto_tricore) -g -O -C link-arg=-Tbsp/tricore-tc4xx/ram-hil.x -C link-arg=build/bsp/tricore_tc4xx_start_ram.o tests/rustc/tricore_tc4d9_hil_hv.rs -o build/rustc/tricore_tc4d9_hil_hv.elf
	readelf -h build/rustc/tricore_tc4d9_hil_hv.elf | grep -q "0x80000"
	python3 scripts/elf32_util.py check-ram build/rustc/tricore_tc4d9_hil_hv.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/rustc/tricore_tc4d9_hil_hv.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc/tricore_tc4d9_hil_hv.elf > build/rustc/tricore_tc4d9_hil_hv.dis
	$(call CHECK_DISASM,build/rustc/tricore_tc4d9_hil_hv.dis,hv,"mtdcr" "mfdcr" "rfh" "hvcall 7" "hvcall 42")
	@echo "RAM-only TC4D9XP virtualization (+hv) HIL ELF verified."

hil-tc4d9-hv: check-hil-env build-tc4d9-hil-hv ## Run TC4D9XP +hv HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-hv.py --elf build/rustc/tricore_tc4d9_hil_hv.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-c: install-toolchain build/bsp/tricore_tc4xx_start_ram.o ## Build TC4D9XP C++17 HIL ELF
	@mkdir -p build/clang-hil
	$(TOOLCHAIN_BIN)/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -ffunction-sections -fdata-sections -Wl,--gc-sections -nostartfiles build/bsp/tricore_tc4xx_start_ram.o -T bsp/tricore-tc4xx/ram-hil.x tests/clang/tc4d9_hil_c.cpp -lm -o build/clang-hil/tc4d9_hil_c.elf
	readelf -h build/clang-hil/tc4d9_hil_c.elf | grep -q "0x80000"
	readelf -S build/clang-hil/tc4d9_hil_c.elf | grep -q "\.eh_frame" && readelf -S build/clang-hil/tc4d9_hil_c.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/tc4d9_hil_c.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/clang-hil/tc4d9_hil_c.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/clang-hil/tc4d9_hil_c.elf > build/clang-hil/tc4d9_hil_c.dis
	$(call CHECK_DISASM,build/clang-hil/tc4d9_hil_c.dis,tc4d9_hil_c,"add\.df " "swap\.w " "\[a0\]" "\[a1\]" "__cxa_throw")
	@echo "RAM-only TC4D9XP C++17 HIL ELF (tc18 DFPU, RTTI, EH, setjmp, spinlocks, A0/A1 SDA) verified."

hil-tc4d9-c: check-hil-env build-tc4d9-hil-c ## Run TC4D9XP C++17 HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-c.py --elf build/clang-hil/tc4d9_hil_c.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-smp: install-toolchain build/bsp/tricore_tc4xx_start_ram.o ## Build TC4D9XP dual-core C++17 SMP HIL ELF
	@mkdir -p build/clang-hil
	cat crates/rustauto-atomic64/src/lib.rs > build/clang-hil/atomic64_static.rs
	printf '\n#[panic_handler]\nfn _a64_panic(_: &core::panic::PanicInfo) -> ! { loop {} }\n' >> build/clang-hil/atomic64_static.rs
	$(call RUSTC_NOSTD,tricore-tc18-unknown-none-eabi) --crate-name rustauto_atomic64 --crate-type staticlib -C opt-level=z -C panic=abort build/clang-hil/atomic64_static.rs -o build/clang-hil/librustauto_atomic64.a
	$(TOOLCHAIN_BIN)/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -fexceptions -frtti -Os -g -Wall -Werror -ffunction-sections -fdata-sections -Wl,--gc-sections -Iruntime/c/src -nostartfiles build/bsp/tricore_tc4xx_start_ram.o -T bsp/tricore-tc4xx/ram-hil.x tests/clang/tc4d9_hil_smp.cpp build/clang-hil/librustauto_atomic64.a -o build/clang-hil/tc4d9_hil_smp.elf
	readelf -h build/clang-hil/tc4d9_hil_smp.elf | grep -q "0x80000"
	readelf -S build/clang-hil/tc4d9_hil_smp.elf | grep -q "\.eh_frame" && readelf -S build/clang-hil/tc4d9_hil_smp.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/tc4d9_hil_smp.elf --profile tc4d9
	$(LLVM_DWARFDUMP) --verify build/clang-hil/tc4d9_hil_smp.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/clang-hil/tc4d9_hil_smp.elf > build/clang-hil/tc4d9_hil_smp.dis
	$(call CHECK_DISASM,build/clang-hil/tc4d9_hil_smp.dis,tc4d9_hil_smp,"swap\.w " "__atomic_fetch_add_8" "__cxa_throw" "__tc4d9_cpu1_entry")
	@echo "RAM-only TC4D9XP dual-core CPU0+CPU1 SMP HIL ELF verified."

hil-tc4d9-smp: check-hil-env build-tc4d9-hil-smp ## Run TC4D9XP dual-core SMP HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-smp.py --elf build/clang-hil/tc4d9_hil_smp.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-std: install-toolchain ## Build TC4D9XP Rust std + panic=unwind HIL ELF
	@mkdir -p build/rustc-std
	$(call RUSTC_TC,tricore-tc18-unknown-rustauto-eabi) -C opt-level=z -C lto=fat -g -C panic=unwind -C link-arg=-Tbsp/tricore-tc4xx/ram-hil-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/tc4d9_hil_std.rs -o build/rustc-std/tc4d9_hil_std.elf
	readelf -h build/rustc-std/tc4d9_hil_std.elf | grep -q "0x80000"
	readelf -S build/rustc-std/tc4d9_hil_std.elf | grep -q "\.eh_frame" && readelf -S build/rustc-std/tc4d9_hil_std.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "rust_eh_personality" && $(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "_Unwind_RaiseException" && $(LLVM_NM) build/rustc-std/tc4d9_hil_std.elf | grep -q "_Unwind_Resume"
	python3 scripts/elf32_util.py check-ram build/rustc-std/tc4d9_hil_std.elf --profile tc4d9-std
	$(LLVM_DWARFDUMP) --verify build/rustc-std/tc4d9_hil_std.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc-std/tc4d9_hil_std.elf > build/rustc-std/tc4d9_hil_std.dis
	$(call CHECK_DISASM,build/rustc-std/tc4d9_hil_std.dis,tc4d9_hil_std,"debug" "mfcr " "(add|mul)\.df ")
	@echo "RAM-only TC4D9XP Rust std + panic=unwind HIL ELF verified."

hil-tc4d9-std: check-hil-env build-tc4d9-hil-std ## Run TC4D9XP Rust std HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-std.py --elf build/rustc-std/tc4d9_hil_std.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

build-tc4d9-hil-std-smp: install-toolchain ## Build TC4D9XP dual-core Rust std SMP HIL ELF
	@mkdir -p build/rustc-std
	$(call RUSTC_TC,tricore-tc18-unknown-rustauto-eabi) --crate-name rustauto_tricore --crate-type rlib -C opt-level=z crates/rustauto-tricore/src/lib.rs -o build/rustc-std/librustauto_tricore.rlib
	$(call RUSTC_TC,tricore-tc18-unknown-rustauto-eabi) -C opt-level=z -C lto=fat -g -C panic=unwind --extern rustauto_tricore=build/rustc-std/librustauto_tricore.rlib -C link-arg=-Tbsp/tricore-tc4xx/ram-hil-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/tc4d9_hil_std_smp.rs -o build/rustc-std/tc4d9_hil_std_smp.elf
	readelf -h build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "0x80000"
	readelf -S build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "\.eh_frame" && readelf -S build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "rust_eh_personality" && $(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "_Unwind_RaiseException" && $(LLVM_NM) build/rustc-std/tc4d9_hil_std_smp.elf | grep -q "__tc4d9_cpu1_entry"
	python3 scripts/elf32_util.py check-ram build/rustc-std/tc4d9_hil_std_smp.elf --profile tc4d9-std
	$(LLVM_DWARFDUMP) --verify build/rustc-std/tc4d9_hil_std_smp.elf
	$(LLVM_OBJDUMP) -d --mcpu=tc49x build/rustc-std/tc4d9_hil_std_smp.elf > build/rustc-std/tc4d9_hil_std_smp.dis
	$(call CHECK_DISASM,build/rustc-std/tc4d9_hil_std_smp.dis,tc4d9_hil_std_smp,"debug" "mfcr " "(cmpswap|swap)\.w ")
	@echo "RAM-only TC4D9XP dual-core Rust std + panic=unwind SMP HIL ELF verified."

hil-tc4d9-std-smp: check-hil-env build-tc4d9-hil-std-smp ## Run TC4D9XP dual-core Rust std SMP HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-std-smp.py --elf build/rustc-std/tc4d9_hil_std_smp.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

hil-tc4d9-dwarf: check-hil-env build-tc4d9-hil ## Run TC4D9XP DWARF debug HIL test
	$(HIL_PYTHON) scripts/hil-tc4d9-dwarf.py --elf build/rustc/tricore_tc4d9_hil.elf --workspace "$(WINIDEA_WORKSPACE)" $(HIL_ARGS)

# --- RH850/U2B24E (G4MH) ---
build-u2b24e-hil: build-sysroot build-rh850-hal build/bsp/rh850_start_ram.o ## Build U2B24E RAM-only HIL ELF
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_rh850) -g -O -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil.rs -o build/rustc/rh850_u2b24e_hil.elf
	readelf -h build/rustc/rh850_u2b24e_hil.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil.elf
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil.elf --mode base --backend dry-run

build-u2b24e-hil-ext: build-sysroot build-rh850-hal build/bsp/rh850_start_ram.o ## Build U2B24E extended HIL ELFs (-O2, -Oz)
	@mkdir -p build/rustc
	@set -e; for opt in 2 z; do \
		$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_rh850) -g -C opt-level=$$opt -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil_ext.rs -o build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf; \
		readelf -h build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf | grep -q "0x301501"; \
		$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf; \
		python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_O$$opt.elf --mode ext --backend dry-run; \
	done

build-u2b24e-hil-hv: build-sysroot build-rh850-hal build/bsp/rh850_start_ram.o ## Build U2B24E +hv HIL ELF
	@mkdir -p build/rustc
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_rh850) -g -O -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b.x -C link-arg=build/bsp/rh850_start_ram.o tests/rustc/rh850_u2b24e_hil_hv.rs -o build/rustc/rh850_u2b24e_hil_hv.elf
	readelf -h build/rustc/rh850_u2b24e_hil_hv.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/rustc/rh850_u2b24e_hil_hv.elf
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/rustc/rh850_u2b24e_hil_hv.elf > build/rustc/rh850_u2b24e_hil_hv.dis
	$(call CHECK_DISASM,build/rustc/rh850_u2b24e_hil_hv.dis,rh850 hv,"hvtrap[[:space:]]+7" "hvtrap[[:space:]]+21" "eiret")
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_hv.elf --mode hv --backend dry-run

build-u2b24e-hil-c: install-toolchain build/bsp/rh850_start_ram.o ## Build U2B24E C++17 HIL ELF
	@mkdir -p build/clang-hil
	$(TOOLCHAIN_BIN)/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -fexceptions -frtti -O2 -g -Wall -Werror -nostartfiles build/bsp/rh850_start_ram.o -T bsp/rh850-u2x/ram-hil-u2b.x tests/clang/u2b24e_hil_c.cpp -lm -o build/clang-hil/u2b24e_hil_c.elf
	readelf -h build/clang-hil/u2b24e_hil_c.elf | grep -q "0x301501"
	readelf -S build/clang-hil/u2b24e_hil_c.elf | grep -q "\.eh_frame" && readelf -S build/clang-hil/u2b24e_hil_c.elf | grep -q "\.gcc_except_table"
	python3 scripts/elf32_util.py check-ram build/clang-hil/u2b24e_hil_c.elf --profile u2b24e-c
	$(LLVM_DWARFDUMP) --verify build/clang-hil/u2b24e_hil_c.elf
	$(LLVM_OBJDUMP) -d --mcpu=rh850g4mh build/clang-hil/u2b24e_hil_c.elf > build/clang-hil/u2b24e_hil_c.dis
	$(call CHECK_DISASM,build/clang-hil/u2b24e_hil_c.dis,u2b24e_hil_c,"addf\.d " "ldl\.w " "\[gp\]|\[r4\]|$(COMMA) (gp|r4)$(COMMA) " "__cxa_throw")
	@echo "RAM-only RH850/U2B24E C++17 HIL ELF (G4MH DFPU, RTTI, EH, setjmp, spinlocks, GP SDA) verified."

build-u2b24e-hil-std: install-toolchain ## Build U2B24E Rust std + panic=unwind HIL ELF
	@mkdir -p build/rustc-std
	$(call RUSTC_TC,rh850-g4mh-unknown-rustauto-eabi) -C opt-level=z -C lto=fat -g -C panic=unwind -C link-arg=-Tbsp/rh850-u2x/ram-hil-u2b-std.x -C link-arg=-z -C link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff tests/rustc/rh850_u2b24e_hil_std.rs -o build/rustc-std/rh850_u2b24e_hil_std.elf
	readelf -h build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "0x301501"
	readelf -S build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "\.eh_frame" && readelf -S build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "\.gcc_except_table"
	$(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "rust_eh_personality" && $(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "_Unwind_RaiseException" && $(LLVM_NM) build/rustc-std/rh850_u2b24e_hil_std.elf | grep -q "_Unwind_Resume"
	$(LLVM_DWARFDUMP) --verify build/rustc-std/rh850_u2b24e_hil_std.elf
	python3 scripts/hil-u2b24e.py --elf build/rustc-std/rh850_u2b24e_hil_std.elf --mode std --backend dry-run
	@echo "RAM-only RH850/U2B24E Rust std + panic=unwind HIL ELF verified."

hil-u2b24e: build-u2b24e-hil ## Run U2B24E base HIL test
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil.elf --mode base $(RH850_HIL_FLAGS)

hil-u2b24e-ext: build-u2b24e-hil-ext ## Run U2B24E extended HIL tests
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_O2.elf --mode ext $(RH850_HIL_FLAGS)
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_Oz.elf --mode ext $(RH850_HIL_FLAGS)

hil-u2b24e-hv: build-u2b24e-hil-hv ## Run U2B24E +hv HIL test
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_hv.elf --mode hv $(RH850_HIL_FLAGS)

hil-u2b24e-std: build-u2b24e-hil-std ## Run U2B24E Rust std HIL test
	python3 scripts/hil-u2b24e.py --elf build/rustc-std/rh850_u2b24e_hil_std.elf --mode std $(RH850_HIL_FLAGS)

RH850_SERIAL_PORT ?= /dev/ttyUSB0
RH850_SERIAL_BAUD ?= 115200
RH850_RFP_TOOL ?= e2l

.PHONY: build-u2b24e-ram-loader flash-u2b24e-ram-loader hil-u2b24e-serial test-u2b24e-ram-loader-qemu

build-u2b24e-ram-loader: build-sysroot build-rh850-hal install-toolchain ## Build RH850/U2B24-E resident UART RAM-loader (real board + QEMU)
	@mkdir -p build/hil
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj \
		bsp/rh850-u2x/ram-loader/start_loader.s -o build/hil/u2b24e_start_loader.o
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_rh850) \
		-g -C opt-level=z --check-cfg 'cfg(board, values("qemu_u2b", "u2b24e_tb"))' \
		--cfg 'board="u2b24e_tb"' \
		-C link-arg=-Tbsp/rh850-u2x/ram-loader/ram-loader.x \
		-C link-arg=build/hil/u2b24e_start_loader.o \
		bsp/rh850-u2x/ram-loader/ram_loader.rs -o build/hil/u2b24e_ram_loader.elf
	$(TOOLCHAIN_BIN)/llvm-objcopy -O srec build/hil/u2b24e_ram_loader.elf build/hil/u2b24e_ram_loader.mot
	$(LLVM_DWARFDUMP) --verify build/hil/u2b24e_ram_loader.elf
	python3 scripts/hil-u2b24e.py --elf build/hil/u2b24e_ram_loader.elf --flash --backend dry-run
	$(call RUSTC_NOSTD_HAL,rh850-g4mh-unknown-none-eabi,rustauto_rh850) \
		-g -C opt-level=z --check-cfg 'cfg(board, values("qemu_u2b", "u2b24e_tb"))' \
		--cfg 'board="qemu_u2b"' \
		-C link-arg=-Tbsp/rh850-u2x/ram-loader/ram-loader.x \
		-C link-arg=build/hil/u2b24e_start_loader.o \
		bsp/rh850-u2x/ram-loader/ram_loader.rs -o build/hil/u2b24e_ram_loader_qemu.elf
	$(LLVM_DWARFDUMP) --verify build/hil/u2b24e_ram_loader_qemu.elf
	@echo "RH850/U2B24-E resident RAM-loader built (real board .elf/.mot + QEMU .elf)."

flash-u2b24e-ram-loader: build-u2b24e-ram-loader ## One-time flash of U2B24-E resident RAM-loader via rfp-cli (e2l/e2)
	python3 scripts/hil-u2b24e.py --elf build/hil/u2b24e_ram_loader.elf \
		--flash --backend rfp --rfp-tool $(RH850_RFP_TOOL)

hil-u2b24e-serial: build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv build-u2b24e-hil-std ## Run U2B24-E HIL suites over USB-C UART RAM-loader
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil.elf --mode base \
		--backend serial --serial-port $(RH850_SERIAL_PORT) --serial-baud $(RH850_SERIAL_BAUD)
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_ext_O2.elf --mode ext \
		--backend serial --serial-port $(RH850_SERIAL_PORT) --serial-baud $(RH850_SERIAL_BAUD)
	python3 scripts/hil-u2b24e.py --elf build/rustc/rh850_u2b24e_hil_hv.elf --mode hv \
		--backend serial --serial-port $(RH850_SERIAL_PORT) --serial-baud $(RH850_SERIAL_BAUD)
	python3 scripts/hil-u2b24e.py --elf build/rustc-std/rh850_u2b24e_hil_std.elf --mode std \
		--backend serial --serial-port $(RH850_SERIAL_PORT) --serial-baud $(RH850_SERIAL_BAUD)

test-u2b24e-ram-loader-qemu: build-u2b24e-ram-loader build-u2b24e-hil ## Verify U2B24-E serial RAM-loader end-to-end on qemu-system-rh850
	@QEMU_BIN=$$(command -v qemu-system-rh850 || { test -x "$$HOME/bin/qemu-system-rh850" && echo "$$HOME/bin/qemu-system-rh850"; } || true); \
	if [ -z "$$QEMU_BIN" ]; then \
		echo "[ram-loader-qemu] SKIP: qemu-system-rh850 not found"; \
		exit 0; \
	fi; \
	python3 -c 'import re, subprocess, sys, time; \
p = subprocess.Popen([sys.argv[1], "-M", "rh850-u2b", "-cpu", "g4mh2", "-nographic", "-serial", "pty", "-kernel", "build/hil/u2b24e_ram_loader_qemu.elf"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True); \
pty = None; deadline = time.monotonic() + 5.0; \
exec("try:\n while time.monotonic() < deadline and pty is None:\n  m = re.search(r\"(/dev/pts/[0-9]+)\", p.stdout.readline()); pty = m.group(1) if m else None\n assert pty, \"No PTY from qemu-system-rh850\"\n subprocess.run([sys.executable, \"scripts/hil-u2b24e.py\", \"--elf\", \"build/rustc/rh850_u2b24e_hil.elf\", \"--mode\", \"base\", \"--backend\", \"serial\", \"--serial-port\", pty, \"--serial-baud\", \"115200\", \"--serial-timeout\", \"20\"], check=True)\nfinally:\n p.terminate(); p.wait(timeout=5)")' "$$QEMU_BIN"
