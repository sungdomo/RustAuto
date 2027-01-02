##@ Clang, C/C++, Examples & Fuzz Verification

CMAKE_VALIDATION_SUBTARGETS := \
	test-cmake-validation-toolchain \
	test-cmake-validation-board \
	test-cmake-validation-safety-check \
	test-cmake-validation-stack-check \
	test-cmake-validation-memory-report \
	test-cmake-validation-staticlib-mock \
	test-cmake-validation-staticlib-py \
	test-cmake-validation-clang-tidy \
	test-cmake-validation-space-path

.PHONY: test-lit test-clang test-c-ffi test-c-diff test-standalone-c test-startup-parity test-cmake-example \
	test-cmake-validation $(CMAKE_VALIDATION_SUBTARGETS) test-lto test-c-fuzz test-installed-c-ffi

test-lit: build-c-runtime ## Run LLVM lit test suite
	python3 $(LLVM_LIT) -v tests/lit

test-clang: ## Verify Clang C11 and freestanding C++17 builds
	@mkdir -p build/clang
	@set -e; for spec in \
		"tricore-unknown-none-eabi:tc37x:tc37:0x100000" \
		"tricore-unknown-none-eabi:tc49x:tc49:0x80000" \
		"rh850-unknown-none-eabi:rh850g4mh:rh850:0x301501" \
		"rh850-unknown-none-eabi:rh850g4mh-fxu:fxu:0x301505"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tgt="$$1"; cpu="$$2"; tag="$$3"; ef="$$4"; \
		$(CLANG_CC) --target=$$tgt -mcpu=$$cpu -ffreestanding -O2 -Wall -Werror -c tests/clang/c_abi_core.c -o build/clang/c_abi_$$tag.o; \
		readelf -h build/clang/c_abi_$$tag.o | grep -q "$$ef"; \
	done
	@set -e; for spec in \
		"tricore-unknown-none-eabi:tc49x:tc49" \
		"rh850-unknown-none-eabi:rh850g4mh:rh850"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tgt="$$1"; cpu="$$2"; tag="$$3"; \
		$(CLANG_CC) --target=$$tgt -mcpu=$$cpu -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang/cpp_$$tag.o; \
		readelf -s build/clang/cpp_$$tag.o | grep -q " cpp_entry$$"; \
	done
	@echo "Clang C11 & freestanding C++17 tests passed for TriCore (tc37x/tc49x) and RH850 (g4mh/fxu)."

test-c-ffi: build-sysroot $(STAGE1_RUST_LLD) build/bsp/tricore_start_qemu.o build/bsp/rh850_start.o ## Verify C <-> Rust FFI (QEMU + ELF/DWARF)
	@mkdir -p build/clang
	$(CLANG_CC) --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -c tests/clang/ffi_c_side.c -o build/clang/ffi_c_tc37.o
	$(CLANG_CC) --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -c tests/clang/ffi_c_side.c -o build/clang/ffi_c_rh850.o
	$(call RUSTC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang/ffi_c_tc37.o tests/clang/ffi_rust_side.rs -o build/clang/ffi_tc37.elf
	$(call RUSTC_NOSTD,rh850-g4mh-unknown-none-eabi) -g -O -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang/ffi_c_rh850.o tests/clang/ffi_rust_side.rs -o build/clang/ffi_rh850.elf
	readelf -h build/clang/ffi_tc37.elf | grep -q "0x100000" && readelf -h build/clang/ffi_rh850.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang/ffi_tc37.elf && $(LLVM_DWARFDUMP) --verify build/clang/ffi_rh850.elf
	python3 scripts/run-qemu-check.py "build/clang/ffi_tc37.elf=335:C<->Rust FFI"
	python3 scripts/run-qemu-check.py --arch rh850 --optional "build/clang/ffi_rh850.elf=335:C<->Rust FFI (RH850)"
	@echo "C <-> Rust FFI tests passed (TriCore QEMU + RH850 ELF/DWARF)."

test-c-diff: build-c-runtime ## Run C differential tests on QEMU
	HOST_CC="$(HOST_CC)" HOST_CXX="$(HOST_CXX)" python3 scripts/c-differential-qemu.py

test-standalone-c: install-toolchain ## Verify standalone C11/C++17 apps and exceptions
	TOOLCHAIN_BIN="$(TOOLCHAIN_BIN)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" LLVM_NM="$(LLVM_NM)" \
		LLVM_DWARFDUMP="$(LLVM_DWARFDUMP)" HOST_CC="$(HOST_CC)" HOST_CXX="$(HOST_CXX)" \
		python3 scripts/test-standalone-c.py

test-startup-parity: build-c-runtime ## Verify TriCore & RH850 startup/linker parity and --defsym/weak overrides
	LLVM_MC="$(LLVM_MC)" LLD="$(LLD)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" \
		python3 scripts/test-startup-parity.py

test-cmake-validation-toolchain:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/toolchain"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/mock-tc/bin" "$$root/partial-tc/bin" "$$root/standalone-cmake" "$$root/probe-none"; \
	for b in clang clang++ ld.lld; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/mock-tc/bin/$$b"; \
		chmod +x "$$root/mock-tc/bin/$$b"; \
	done; \
	for b in clang clang++; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/partial-tc/bin/$$b"; \
		chmod +x "$$root/partial-tc/bin/$$b"; \
	done; \
	cp "$(CURDIR)"/cmake/*.cmake "$$root/standalone-cmake/"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_none LANGUAGES NONE)\nfile(WRITE "$${CMAKE_CURRENT_BINARY_DIR}/tc_vars.txt" "ABI=$${RUSTAUTO_ABI}\\nCTGT=$${CMAKE_C_COMPILER_TARGET}\\nCXXTGT=$${CMAKE_CXX_COMPILER_TARGET}\\nASMTGT=$${CMAKE_ASM_COMPILER_TARGET}\\nCFLAGS=$${CMAKE_C_FLAGS_INIT}\\nCXXFLAGS=$${CMAKE_CXX_FLAGS_INIT}\\nASMFLAGS=$${CMAKE_ASM_FLAGS_INIT}\\nLDFLAGS=$${CMAKE_EXE_LINKER_FLAGS_INIT}\\nTRY=$${CMAKE_TRY_COMPILE_PLATFORM_VARIABLES}\\n")\n' > "$$root/probe-none/CMakeLists.txt"; \
	for tc in tricore-rustauto.cmake rh850-rustauto.cmake; do \
		if cmake -S examples/cmake-cpp-demo -B "$$root/bad-tc-$$tc" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR=/nonexistent/path >"$$root/bad-tc-$$tc.log" 2>&1; then \
			echo "ERROR: expected bad RUSTAUTO_TOOLCHAIN_DIR to fail for $$tc" >&2; exit 1; \
		fi; \
		grep -q "RUSTAUTO_TOOLCHAIN_DIR" "$$root/bad-tc-$$tc.log"; \
		grep -q "bin/clang" "$$root/bad-tc-$$tc.log"; \
		! grep -q "The C compiler" "$$root/bad-tc-$$tc.log"; \
	done; \
	if cmake -S examples/cmake-cpp-demo -B "$$root/partial-tc-build" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/partial-tc" >"$$root/partial-tc.log" 2>&1; then \
		echo "ERROR: expected missing ld.lld to fail" >&2; exit 1; \
	fi; \
	grep -q "RUSTAUTO_TOOLCHAIN_DIR" "$$root/partial-tc.log"; \
	grep -q "bin/ld.lld" "$$root/partial-tc.log"; \
	if cmake -S examples/cmake-cpp-demo -B "$$root/bad-cpu-tc" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_CPU=tc397 >"$$root/bad-cpu-tc.log" 2>&1; then \
		echo "ERROR: expected invalid TriCore CPU tc397 to fail" >&2; exit 1; \
	fi; \
	grep -q "tc397" "$$root/bad-cpu-tc.log"; \
	tr '\n' ' ' < "$$root/bad-cpu-tc.log" | tr -s ' ' | grep -q "tc27x, tc37x, tc39x, tc49x, tc4dx"; \
	if cmake -S examples/cmake-cpp-demo -B "$$root/bad-cpu-rh" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_CPU=g4mh >"$$root/bad-cpu-rh.log" 2>&1; then \
		echo "ERROR: expected invalid RH850 CPU g4mh to fail" >&2; exit 1; \
	fi; \
	grep -q "g4mh" "$$root/bad-cpu-rh.log"; \
	tr '\n' ' ' < "$$root/bad-cpu-rh.log" | tr -s ' ' | grep -q "rh850g3m, rh850g3kh, rh850g4mh, rh850g4mh-fxu"; \
	for spec in "tricore-rustauto.cmake:tc37x" "tricore-rustauto.cmake:tc49x" "rh850-rustauto.cmake:rh850g3m" "rh850-rustauto.cmake:rh850g4mh"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; \
		cmake -S "$$root/probe-none" -B "$$root/ok-$$cpu" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_CPU="$$cpu" >/dev/null; \
		grep -qx "ABI=eabi" "$$root/ok-$$cpu/tc_vars.txt"; \
		grep -q "RUSTAUTO_ABI" "$$root/ok-$$cpu/tc_vars.txt"; \
		grep -q "RUSTAUTO_LINKER_MAP" "$$root/ok-$$cpu/tc_vars.txt"; \
		grep -q "RUSTAUTO_LINKER_CREF" "$$root/ok-$$cpu/tc_vars.txt"; \
	done; \
	if cmake -S "$$root/probe-none" -B "$$root/bad-abi-tc" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_ABI=ccrh >"$$root/bad-abi-tc.log" 2>&1; then \
		echo "ERROR: expected TriCore RUSTAUTO_ABI=ccrh to fail" >&2; exit 1; \
	fi; \
	grep -q "RUSTAUTO_ABI='ccrh'" "$$root/bad-abi-tc.log"; \
	if cmake -S "$$root/probe-none" -B "$$root/bad-abi-rh" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_ABI=invalid >"$$root/bad-abi-rh.log" 2>&1; then \
		echo "ERROR: expected invalid RH850 RUSTAUTO_ABI=invalid to fail" >&2; exit 1; \
	fi; \
	grep -q "RUSTAUTO_ABI='invalid'" "$$root/bad-abi-rh.log"; \
	for cpu in rh850g3m rh850g3kh rh850g4mh rh850g4mh-fxu; do \
		cmake -S "$$root/probe-none" -B "$$root/ok-ccrh-$$cpu" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_ABI=ccrh >/dev/null; \
		grep -qx "ABI=ccrh" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -qx "CTGT=rh850-unknown-none-ccrh" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -qx "CXXTGT=rh850-unknown-none-ccrh" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -qx "ASMTGT=rh850-unknown-none-ccrh" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -q "^CFLAGS=-mcpu=$$cpu -mabi=ccrh -ffunction-sections -fdata-sections -fstack-size-section" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -q "^CXXFLAGS=-mcpu=$$cpu -mabi=ccrh -fno-exceptions -fno-rtti -ffunction-sections -fdata-sections -fstack-size-section" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -qx "ASMFLAGS=-mcpu=$$cpu -mabi=ccrh" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		grep -qx "LDFLAGS=-mcpu=$$cpu -mabi=ccrh -Wl,--gc-sections -Wl,--print-memory-usage" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
		! grep -q "include/autosar" "$$root/ok-ccrh-$$cpu/tc_vars.txt"; \
	done; \
	for spec in \
		"tricore-rustauto.cmake:tc37x:eabi:tricore/tc162" \
		"tricore-rustauto.cmake:tc49x:eabi:tricore/tc18" \
		"rh850-rustauto.cmake:rh850g3m:eabi:rh850/g3m" \
		"rh850-rustauto.cmake:rh850g4mh:eabi:rh850/g4mh" \
		"rh850-rustauto.cmake:rh850g4mh-fxu:eabi:rh850/g4mh-fxu" \
		"rh850-rustauto.cmake:rh850g3m:ccrh:rh850/g3m-ccrh" \
		"rh850-rustauto.cmake:rh850g4mh:ccrh:rh850/g4mh-ccrh" \
		"rh850-rustauto.cmake:rh850g4mh-fxu:ccrh:rh850/g4mh-fxu-ccrh"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; abi="$$3"; mdir="$$4"; \
		cmake -S "$$root/probe-none" -B "$$root/autosar-off-$$cpu-$$abi" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_ABI="$$abi" \
			-DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=OFF >/dev/null; \
		! grep -q "include/autosar" "$$root/autosar-off-$$cpu-$$abi/tc_vars.txt"; \
		cmake -S "$$root/probe-none" -B "$$root/autosar-on-$$cpu-$$abi" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_ABI="$$abi" \
			-DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON >/dev/null; \
		grep -q "RUSTAUTO_ENABLE_AUTOSAR_HEADERS" "$$root/autosar-on-$$cpu-$$abi/tc_vars.txt"; \
		grep -q "^CFLAGS=.*-isystem \"$$root/mock-tc/lib/clang-runtimes/$$mdir/include/autosar\"" "$$root/autosar-on-$$cpu-$$abi/tc_vars.txt"; \
		grep -q "^CXXFLAGS=.*-isystem \"$$root/mock-tc/lib/clang-runtimes/$$mdir/include/autosar\"" "$$root/autosar-on-$$cpu-$$abi/tc_vars.txt"; \
	done; \
	mkdir -p "$$root/installed-prefix/share/rustauto/cmake" "$$root/installed-prefix/bin"; \
	cp "$(CURDIR)"/cmake/*.cmake "$$root/installed-prefix/share/rustauto/cmake/"; \
	cp "$$root/mock-tc/bin/"* "$$root/installed-prefix/bin/"; \
	env -u RUSTAUTO_TOOLCHAIN_DIR -u RUSTAUTO_HOME cmake -S "$$root/probe-none" -B "$$root/ok-installed-prefix" \
		-DCMAKE_TOOLCHAIN_FILE="$$root/installed-prefix/share/rustauto/cmake/tricore-rustauto.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_TOOLCHAIN_DIR:PATH=$$root/installed-prefix" "$$root/ok-installed-prefix/CMakeCache.txt"; \
	mkdir -p "$$root/home-root/current/bin"; \
	cp "$$root/mock-tc/bin/"* "$$root/home-root/current/bin/"; \
	env -u RUSTAUTO_TOOLCHAIN_DIR RUSTAUTO_HOME="$$root/home-root" cmake -S "$$root/probe-none" -B "$$root/ok-rustauto-home" \
		-DCMAKE_TOOLCHAIN_FILE="$$root/standalone-cmake/tricore-rustauto.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_TOOLCHAIN_DIR:PATH=$$root/home-root/current" "$$root/ok-rustauto-home/CMakeCache.txt"

test-cmake-validation-board:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/board"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/mock-tc/bin" "$$root/probe-board"; \
	for b in clang clang++ ld.lld llvm-mc; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/mock-tc/bin/$$b"; \
		chmod +x "$$root/mock-tc/bin/$$b"; \
	done; \
	printf 'int main(void) { return 0; }\n' > "$$root/probe-board/main.c"; \
	printf 'cmake_minimum_required(VERSION 3.21)\nproject(probe_board LANGUAGES C)\nadd_executable(probe_app.elf main.c)\nif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_KW")\n  rustauto_configure_board(probe_app.elf BAD_FLAG 1)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SKIP_LD")\n  rustauto_configure_board(probe_app.elf SKIP_LINKER_SCRIPT)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SKIP_ALL")\n  rustauto_configure_board(probe_app.elf SKIP_LINKER_SCRIPT SKIP_STARTUP SKIP_BOOT_HEADER)\nelse()\n  rustauto_configure_board(probe_app.elf)\nendif()\nget_target_property(_lopts probe_app.elf LINK_OPTIONS)\nget_target_property(_llnk probe_app.elf LINK_LIBRARIES)\nget_target_property(_ldeps probe_app.elf LINK_DEPENDS)\nfile(WRITE "$${CMAKE_CURRENT_BINARY_DIR}/board_props.txt" "BOARD=$${RUSTAUTO_BOARD}\\nTRY=$${CMAKE_TRY_COMPILE_PLATFORM_VARIABLES}\\nLOPTS=$${_lopts}\\nLLNK=$${_llnk}\\nLDEPS=$${_ldeps}\\n")\n' > "$$root/probe-board/CMakeLists.txt"; \
	for tc in tricore-rustauto.cmake rh850-rustauto.cmake; do \
		tag="$${tc%%-*}"; \
		cmake -S "$$root/probe-board" -B "$$root/default-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF \
			-DCMAKE_C_COMPILER_WORKS=TRUE >/dev/null; \
		grep -qx "BOARD=" "$$root/default-$$tag/board_props.txt"; \
		grep -q "RUSTAUTO_BOARD" "$$root/default-$$tag/board_props.txt"; \
		! grep -q -- "-nostartfiles" "$$root/default-$$tag/board_props.txt"; \
		! grep -q -- "-T" "$$root/default-$$tag/board_props.txt"; \
		test ! -d "$$root/default-$$tag/rustauto_board"; \
	done; \
	for spec in \
		"tricore-rustauto.cmake:tc37x:iss" \
		"tricore-rustauto.cmake:tc37x:bogus" \
		"rh850-rustauto.cmake:rh850g4mh:qemu" \
		"rh850-rustauto.cmake:rh850g4mh:bogus"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; board="$$3"; \
		if cmake -S "$$root/probe-board" -B "$$root/bad-$$cpu-$$board" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF \
			-DCMAKE_C_COMPILER_WORKS=TRUE \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_BOARD="$$board" >"$$root/bad-$$cpu-$$board.log" 2>&1; then \
			echo "ERROR: expected invalid RUSTAUTO_BOARD=$$board for $$tc to fail" >&2; exit 1; \
		fi; \
		grep -q "RUSTAUTO_BOARD='$$board'" "$$root/bad-$$cpu-$$board.log"; \
	done; \
	if cmake -S "$$root/probe-board" -B "$$root/bad-kw" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_SAFETY_CHECK=OFF \
		-DCMAKE_C_COMPILER_WORKS=TRUE \
		-DRUSTAUTO_BOARD=qemu \
		-DTEST_MODE=BAD_KW >"$$root/bad-kw.log" 2>&1; then \
		echo "ERROR: expected unknown keyword BAD_FLAG to fail" >&2; exit 1; \
	fi; \
	grep -q "BAD_FLAG" "$$root/bad-kw.log"; \
	for spec in \
		"tricore-rustauto.cmake:tc37x:qemu:tricore-tc3xx/qemu-testboard.x:none" \
		"tricore-rustauto.cmake:tc37x:silicon:tricore-tc3xx/memory.x:0x1E9D71CAu" \
		"tricore-rustauto.cmake:tc37x:ram-hil:tricore-tc3xx/memory.x:none" \
		"tricore-rustauto.cmake:tc49x:silicon:tricore-tc4xx/memory.x:0xEDFCDA6Cu" \
		"tricore-rustauto.cmake:tc49x:ram-hil:tricore-tc4xx/ram-hil.x:none" \
		"rh850-rustauto.cmake:rh850g4mh:iss:rh850-u2x/memory.x:none" \
		"rh850-rustauto.cmake:rh850g4mh:silicon:rh850-u2x/memory.x:0xFFFFFFFFu" \
		"rh850-rustauto.cmake:rh850g4mh:ram-hil:rh850-u2x/ram-hil-u2b.x:none"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; board="$$3"; exp_ld="$$4"; exp_boot="$$5"; \
		bdir="$$root/ok-$$cpu-$$board"; \
		cmake -S "$$root/probe-board" -B "$$bdir" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF \
			-DCMAKE_C_COMPILER_WORKS=TRUE \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_BOARD="$$board" >/dev/null; \
		grep -qx "BOARD=$$board" "$$bdir/board_props.txt"; \
		grep -q -- "-T$(CURDIR)/bsp/$$exp_ld" "$$bdir/board_props.txt"; \
		grep -q -- "-nostartfiles" "$$bdir/board_props.txt"; \
		grep -q "rustauto_board_start.o" "$$bdir/board_props.txt"; \
		test -f "$$bdir/rustauto_board/probe_app.elf/rustauto_board_entry.c"; \
		if [ "$$exp_boot" = "none" ]; then \
			test ! -f "$$bdir/rustauto_board/probe_app.elf/rustauto_boot_header.c"; \
		else \
			grep -q "$$exp_boot" "$$bdir/rustauto_board/probe_app.elf/rustauto_boot_header.c"; \
			! grep -q "_Static_assert" "$$bdir/rustauto_board/probe_app.elf/rustauto_boot_header.c"; \
			if command -v cc >/dev/null 2>&1; then \
				cc -std=c99 -Wall -Wextra -Wpedantic -Werror -fsyntax-only "$$bdir/rustauto_board/probe_app.elf/rustauto_boot_header.c"; \
			fi; \
		fi; \
	done; \
	cmake -S "$$root/probe-board" -B "$$root/skip-ld" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_SAFETY_CHECK=OFF \
		-DCMAKE_C_COMPILER_WORKS=TRUE \
		-DRUSTAUTO_CPU=tc37x \
		-DRUSTAUTO_BOARD=silicon \
		-DTEST_MODE=SKIP_LD >/dev/null; \
	! grep -q -- "-T" "$$root/skip-ld/board_props.txt"; \
	grep -q -- "-nostartfiles" "$$root/skip-ld/board_props.txt"; \
	grep -q "rustauto_board_start.o" "$$root/skip-ld/board_props.txt"; \
	grep -q "0x1E9D71CAu" "$$root/skip-ld/rustauto_board/probe_app.elf/rustauto_boot_header.c"; \
	cmake -S "$$root/probe-board" -B "$$root/skip-all" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_SAFETY_CHECK=OFF \
		-DCMAKE_C_COMPILER_WORKS=TRUE \
		-DRUSTAUTO_CPU=tc37x \
		-DRUSTAUTO_BOARD=silicon \
		-DTEST_MODE=SKIP_ALL >/dev/null; \
	! grep -q -- "-T" "$$root/skip-all/board_props.txt"; \
	! grep -q -- "-nostartfiles" "$$root/skip-all/board_props.txt"; \
	! grep -q "rustauto_board_start.o" "$$root/skip-all/board_props.txt"; \
	test ! -f "$$root/skip-all/rustauto_board/probe_app.elf/rustauto_boot_header.c"

test-cmake-validation-safety-check:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/safety-check"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/safety-tc/bin" "$$root/probe-safety"; \
	for b in clang clang++ ld.lld rustauto-safety-check; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/safety-tc/bin/$$b"; \
		chmod +x "$$root/safety-tc/bin/$$b"; \
	done; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_safety LANGUAGES NONE)\nfile(WRITE "$${CMAKE_CURRENT_BINARY_DIR}/launchers.txt" "C=$${CMAKE_C_COMPILER_LAUNCHER}\\nCXX=$${CMAKE_CXX_COMPILER_LAUNCHER}\\n")\n' > "$$root/probe-safety/CMakeLists.txt"; \
	for tc in tricore-rustauto.cmake rh850-rustauto.cmake; do \
		tag="$${tc%%-*}"; \
		env -u RUSTAUTO_SAFETY_CHECK cmake -S "$$root/probe-safety" -B "$$root/sc-default-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" >/dev/null; \
		grep -qx "C=$$root/safety-tc/bin/rustauto-safety-check" "$$root/sc-default-$$tag/launchers.txt"; \
		grep -qx "CXX=$$root/safety-tc/bin/rustauto-safety-check" "$$root/sc-default-$$tag/launchers.txt"; \
		RUSTAUTO_SAFETY_CHECK=OFF cmake -S "$$root/probe-safety" -B "$$root/sc-env-off-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" >/dev/null; \
		grep -qx "C=" "$$root/sc-env-off-$$tag/launchers.txt"; \
		grep -qx "CXX=" "$$root/sc-env-off-$$tag/launchers.txt"; \
		RUSTAUTO_SAFETY_CHECK=OFF cmake -S "$$root/probe-safety" -B "$$root/sc-cli-on-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" \
			-DRUSTAUTO_SAFETY_CHECK=ON >/dev/null; \
		grep -qx "C=$$root/safety-tc/bin/rustauto-safety-check" "$$root/sc-cli-on-$$tag/launchers.txt"; \
		grep -qx "CXX=$$root/safety-tc/bin/rustauto-safety-check" "$$root/sc-cli-on-$$tag/launchers.txt"; \
		RUSTAUTO_SAFETY_CHECK=ON cmake -S "$$root/probe-safety" -B "$$root/sc-cli-off-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF >/dev/null; \
		grep -qx "C=" "$$root/sc-cli-off-$$tag/launchers.txt"; \
		grep -qx "CXX=" "$$root/sc-cli-off-$$tag/launchers.txt"; \
		if RUSTAUTO_SAFETY_CHECK=maybe cmake -S "$$root/probe-safety" -B "$$root/sc-env-bad-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" >"$$root/sc-env-bad-$$tag.log" 2>&1; then \
			echo "ERROR: expected invalid ENV{RUSTAUTO_SAFETY_CHECK}=maybe to fail for $$tc" >&2; exit 1; \
		fi; \
		grep -q "maybe" "$$root/sc-env-bad-$$tag.log"; \
		if env -u RUSTAUTO_SAFETY_CHECK cmake -S "$$root/probe-safety" -B "$$root/sc-cli-bad-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/safety-tc" \
			-DRUSTAUTO_SAFETY_CHECK=maybe >"$$root/sc-cli-bad-$$tag.log" 2>&1; then \
			echo "ERROR: expected invalid -DRUSTAUTO_SAFETY_CHECK=maybe to fail for $$tc" >&2; exit 1; \
		fi; \
		grep -q "maybe" "$$root/sc-cli-bad-$$tag.log"; \
	done

test-cmake-validation-stack-check:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/stack-check"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/standalone-cmake" "$$root/analyzer-dir" "$$root/probe-stack"; \
	cp "$(CURDIR)"/cmake/*.cmake "$$root/standalone-cmake/"; \
	printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_TEST_LOG:-}" ]; then printf "%%s\\n" "$$*" >> "$$RUSTAUTO_TEST_LOG"; fi\n' > "$$root/custom-analyzer"; \
	chmod +x "$$root/custom-analyzer"; \
	cp "$$root/custom-analyzer" "$$root/analyzer-dir/rustauto-stack-analyzer"; \
	chmod +x "$$root/analyzer-dir/rustauto-stack-analyzer"; \
	printf 'int main(void) { return 0; }\n' > "$$root/probe-stack/main.c"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_stack LANGUAGES C)\ninclude("$${STACK_CHECK_MODULE}")\nadd_executable(probe_app main.c)\nif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_KW")\n  rustauto_add_stack_check(probe_app MAX_STACKS 2048)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MISSING_VAL")\n  rustauto_add_stack_check(probe_app MAX_STACK)\nelse()\n  rustauto_add_stack_check(probe_app MAX_STACK 2048 MAX_CSA 16 INDIRECT_CALLS bounds.txt)\nendif()\n' > "$$root/probe-stack/CMakeLists.txt"; \
	RUSTAUTO_STACK_ANALYZER="$$root/custom-analyzer" cmake -S "$$root/probe-stack" -B "$$root/env-inrepo" \
		-DSTACK_CHECK_MODULE="$(CURDIR)/cmake/rustauto-stack-check.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_STACK_ANALYZER:FILEPATH=$$root/custom-analyzer" "$$root/env-inrepo/CMakeCache.txt"; \
	RUSTAUTO_STACK_ANALYZER="$$root/custom-analyzer" cmake -S "$$root/probe-stack" -B "$$root/env-standalone" \
		-DSTACK_CHECK_MODULE="$$root/standalone-cmake/rustauto-stack-check.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_STACK_ANALYZER:FILEPATH=$$root/custom-analyzer" "$$root/env-standalone/CMakeCache.txt"; \
	RUSTAUTO_STACK_ANALYZER="$$root/analyzer-dir" cmake -S "$$root/probe-stack" -B "$$root/env-dir" \
		-DSTACK_CHECK_MODULE="$$root/standalone-cmake/rustauto-stack-check.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_STACK_ANALYZER:FILEPATH=$$root/analyzer-dir/rustauto-stack-analyzer" "$$root/env-dir/CMakeCache.txt"; \
	if RUSTAUTO_STACK_ANALYZER="$$root/custom-analyzer" cmake -S "$$root/probe-stack" -B "$$root/bad-kw" \
		-DSTACK_CHECK_MODULE="$(CURDIR)/cmake/rustauto-stack-check.cmake" \
		-DTEST_MODE=BAD_KW >"$$root/bad-kw.log" 2>&1; then \
		echo "ERROR: expected unknown keyword MAX_STACKS to fail" >&2; exit 1; \
	fi; \
	grep -q "MAX_STACKS" "$$root/bad-kw.log"; \
	if RUSTAUTO_STACK_ANALYZER="$$root/custom-analyzer" cmake -S "$$root/probe-stack" -B "$$root/missing-val" \
		-DSTACK_CHECK_MODULE="$(CURDIR)/cmake/rustauto-stack-check.cmake" \
		-DTEST_MODE=MISSING_VAL >"$$root/missing-val.log" 2>&1; then \
		echo "ERROR: expected MAX_STACK without value to fail" >&2; exit 1; \
	fi; \
	grep -q "MAX_STACK" "$$root/missing-val.log"; \
	RUSTAUTO_TEST_LOG="$$root/post-build.log" cmake --build "$$root/env-inrepo" >/dev/null; \
	grep -q -- "--strict" "$$root/post-build.log"; \
	grep -q -- "--max-stack 2048" "$$root/post-build.log"; \
	grep -q -- "--max-csa 16" "$$root/post-build.log"; \
	grep -q -- "--indirect-calls bounds.txt" "$$root/post-build.log"; \
	RUSTAUTO_TEST_LOG="$$root/target-check.log" cmake --build "$$root/env-inrepo" --target probe_app_stack_check >/dev/null; \
	grep -q -- "--strict" "$$root/target-check.log"; \
	grep -q -- "--max-stack 2048" "$$root/target-check.log"; \
	grep -q -- "--max-csa 16" "$$root/target-check.log"; \
	grep -q -- "--indirect-calls bounds.txt" "$$root/target-check.log"

test-cmake-validation-memory-report:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/memory-report"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/probe-mem"; \
	printf 'int main(void) { return 0; }\n' > "$$root/probe-mem/main.c"; \
	printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_SIZE_LOG:-}" ]; then printf "%%s\\n" "$$*" >> "$$RUSTAUTO_SIZE_LOG"; fi\n' > "$$root/custom-size"; \
	chmod +x "$$root/custom-size"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_mem LANGUAGES C)\ninclude("$${MEM_REPORT_MODULE}")\nadd_executable(probe_app main.c)\nif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_KW")\n  rustauto_add_memory_report(probe_app MAX_USAGES PFLASH0:80%%)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MISSING_VAL")\n  rustauto_add_memory_report(probe_app SCRIPT)\nelse()\n  rustauto_add_memory_report(probe_app SCRIPT memory.x BASELINE old.json MAX_USAGE PFLASH0:80%% DSPR0:64K MAX_DELTA PFLASH0:4K DSPR0:5%% TOP 15 JSON out.json CSV out.csv SECTIONS SYMBOLS)\nendif()\n' > "$$root/probe-mem/CMakeLists.txt"; \
	RUSTAUTO_SIZE="$$root/custom-size" cmake -S "$$root/probe-mem" -B "$$root/mem-inrepo" \
		-DMEM_REPORT_MODULE="$(CURDIR)/cmake/rustauto-memory-report.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_SIZE:FILEPATH=$$root/custom-size" "$$root/mem-inrepo/CMakeCache.txt"; \
	if RUSTAUTO_SIZE="$$root/custom-size" cmake -S "$$root/probe-mem" -B "$$root/mem-bad-kw" \
		-DMEM_REPORT_MODULE="$(CURDIR)/cmake/rustauto-memory-report.cmake" \
		-DTEST_MODE=BAD_KW >"$$root/mem-bad-kw.log" 2>&1; then \
		echo "ERROR: expected unknown keyword MAX_USAGES to fail" >&2; exit 1; \
	fi; \
	grep -q "MAX_USAGES" "$$root/mem-bad-kw.log"; \
	if RUSTAUTO_SIZE="$$root/custom-size" cmake -S "$$root/probe-mem" -B "$$root/mem-missing-val" \
		-DMEM_REPORT_MODULE="$(CURDIR)/cmake/rustauto-memory-report.cmake" \
		-DTEST_MODE=MISSING_VAL >"$$root/mem-missing-val.log" 2>&1; then \
		echo "ERROR: expected SCRIPT without value to fail" >&2; exit 1; \
	fi; \
	grep -q "SCRIPT" "$$root/mem-missing-val.log"; \
	RUSTAUTO_SIZE_LOG="$$root/mem-post-build.log" cmake --build "$$root/mem-inrepo" >/dev/null; \
	grep -q -- "--script memory.x" "$$root/mem-post-build.log"; \
	grep -q -- "--baseline old.json" "$$root/mem-post-build.log"; \
	grep -q -- "--max-usage PFLASH0:80%" "$$root/mem-post-build.log"; \
	grep -q -- "--max-usage DSPR0:64K" "$$root/mem-post-build.log"; \
	grep -q -- "--max-delta PFLASH0:4K" "$$root/mem-post-build.log"; \
	grep -q -- "--max-delta DSPR0:5%" "$$root/mem-post-build.log"; \
	grep -q -- "--top 15" "$$root/mem-post-build.log"; \
	grep -q -- "--json-out out.json" "$$root/mem-post-build.log"; \
	grep -q -- "--csv-out out.csv" "$$root/mem-post-build.log"; \
	grep -q -- "--sections" "$$root/mem-post-build.log"; \
	grep -q -- "--symbols" "$$root/mem-post-build.log"; \
	RUSTAUTO_SIZE_LOG="$$root/mem-target.log" cmake --build "$$root/mem-inrepo" --target probe_app_memory_report >/dev/null; \
	grep -q -- "--script memory.x" "$$root/mem-target.log"; \
	grep -q -- "--baseline old.json" "$$root/mem-target.log"; \
	grep -q -- "--symbols" "$$root/mem-target.log"; \
	grep -q -- "--sections" "$$root/mem-target.log"; \
	rm -rf "$$root/mem-map-only"; \
	RUSTAUTO_SIZE="$$root/custom-size" cmake -S "$$root/probe-mem" -B "$$root/mem-map-only" \
		-DMEM_REPORT_MODULE="$(CURDIR)/cmake/rustauto-memory-report.cmake" >/dev/null; \
	RUSTAUTO_SIZE_LOG="$$root/mem-map-only.log" cmake --build "$$root/mem-map-only" --target probe_app_map_report >/dev/null; \
	test ! -e "$$root/mem-map-only/probe_app"; \
	grep -q -- "^map .*probe_app\.map" "$$root/mem-map-only.log"; \
	grep -q -- "--script memory.x" "$$root/mem-map-only.log"

test-cmake-validation-staticlib-mock:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/staticlib-mock"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/mock-tc/bin" "$$root/probe-staticlib/crate/src" "$$root/staticlib-tc/bin"; \
	for b in clang clang++ ld.lld; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/mock-tc/bin/$$b"; \
		chmod +x "$$root/mock-tc/bin/$$b"; \
	done; \
	for b in clang clang++ ld.lld rustc; do \
		printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_STATICLIB_LOG:-}" ]; then printf "%%s\\n" "$$0 $$* [RUSTC=$${RUSTC:-} RUSTFLAGS=$${RUSTFLAGS:-}]" >> "$$RUSTAUTO_STATICLIB_LOG"; fi\nout=""\nwhile [ $$# -gt 0 ]; do\n  if [ "$$1" = "-o" ]; then out="$$2"; shift 2; continue; fi\n  shift\ndone\nif [ -n "$$out" ]; then mkdir -p "$$(dirname "$$out")"; : > "$$out"; fi\n' > "$$root/staticlib-tc/bin/$$b"; \
		chmod +x "$$root/staticlib-tc/bin/$$b"; \
	done; \
	printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_STATICLIB_LOG:-}" ]; then printf "%%s\\n" "$$0 $$* [RUSTC=$${RUSTC:-} RUSTFLAGS=$${RUSTFLAGS:-}]" >> "$$RUSTAUTO_STATICLIB_LOG"; fi\ntgt=""; tdir=""; prof="debug"\nwhile [ $$# -gt 0 ]; do\n  case "$$1" in\n    --target) tgt="$$2"; shift 2 ;; \n    --target-dir) tdir="$$2"; shift 2 ;; \n    --release) prof="release"; shift ;; \n    --profile) prof="$$2"; shift 2 ;; \n    *) shift ;; \n  esac\ndone\nmkdir -p "$$tdir/$$tgt/$$prof"\n: > "$$tdir/$$tgt/$$prof/librust_dsp.a"\n' > "$$root/staticlib-tc/bin/cargo"; \
	chmod +x "$$root/staticlib-tc/bin/cargo"; \
	if [ -x "$(CURDIR)/build/toolchain/bin/cbindgen" ]; then \
		printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_STATICLIB_LOG:-}" ]; then printf "%%s\\n" "$$0 $$*" >> "$$RUSTAUTO_STATICLIB_LOG"; fi\nexec env -u RUSTC -u RUSTFLAGS "$(CURDIR)/build/toolchain/bin/cbindgen" "$$@"\n' > "$$root/staticlib-tc/bin/cbindgen"; \
	else \
		printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_STATICLIB_LOG:-}" ]; then printf "%%s\\n" "$$0 $$*" >> "$$RUSTAUTO_STATICLIB_LOG"; fi\nout=""\nwhile [ $$# -gt 0 ]; do\n  if [ "$$1" = "--output" ]; then out="$$2"; shift 2; continue; fi\n  shift\ndone\nmkdir -p "$$(dirname "$$out")"\nprintf "/* mock header */\\n" > "$$out"\n' > "$$root/staticlib-tc/bin/cbindgen"; \
	fi; \
	chmod +x "$$root/staticlib-tc/bin/cbindgen"; \
	mkdir -p "$$root/decoy-bin"; \
	printf '#!/bin/sh\necho "ERROR: decoy PATH cbindgen should not be selected over bundled toolchain" >&2\nexit 99\n' > "$$root/decoy-bin/cbindgen"; \
	chmod +x "$$root/decoy-bin/cbindgen"; \
	printf '[workspace]\n\n[package]\nname = "rust_dsp"\nversion = "0.1.0"\nedition = "2024"\n[lib]\ncrate-type = ["staticlib"]\n' > "$$root/probe-staticlib/crate/Cargo.toml"; \
	printf '#![no_std]\n#[unsafe(no_mangle)]\npub extern "C" fn rust_dsp_probe(x: u32) -> u32 { x }\n' > "$$root/probe-staticlib/crate/src/lib.rs"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_staticlib LANGUAGES NONE)\nif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_KW")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" BAD_FLAG 1)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MISSING_RUSTC")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate")\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MISSING_CBINDGEN")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" HEADER "rust_dsp.h")\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SOURCE_MODE")\n  rustauto_add_rust_staticlib(rust_src SOURCE "$${CMAKE_CURRENT_SOURCE_DIR}/crate/src/lib.rs" CRATE_NAME rust_src THIN_LTO)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "ABI_CCRH")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" ABI ccrh)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "ABI_EABI")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" ABI eabi)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "TARGET_CCRH")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" TARGET rh850-g4mh-unknown-none-ccrh)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "TARGET_EABI")\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" TARGET rh850-g4mh-unknown-none-eabi)\nelse()\n  rustauto_add_rust_staticlib(rust_dsp CRATE_DIR "$${CMAKE_CURRENT_SOURCE_DIR}/crate" HEADER "rust_dsp.h" THIN_LTO OFFLINE)\n  get_target_property(_inc rust_dsp INTERFACE_INCLUDE_DIRECTORIES)\n  get_target_property(_copts rust_dsp INTERFACE_COMPILE_OPTIONS)\n  get_target_property(_lopts rust_dsp INTERFACE_LINK_OPTIONS)\n  file(WRITE "$${CMAKE_CURRENT_BINARY_DIR}/props.txt" "INC=$${_inc}\\nCOPTS=$${_copts}\\nLOPTS=$${_lopts}\\n")\nendif()\n' > "$$root/probe-staticlib/CMakeLists.txt"; \
	if cmake -S "$$root/probe-staticlib" -B "$$root/sl-bad-kw" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
		-DTEST_MODE=BAD_KW >"$$root/sl-bad-kw.log" 2>&1; then \
		echo "ERROR: expected unknown keyword BAD_FLAG to fail" >&2; exit 1; \
	fi; \
	grep -q "BAD_FLAG" "$$root/sl-bad-kw.log"; \
	if cmake -S "$$root/probe-staticlib" -B "$$root/sl-no-rustc" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DTEST_MODE=MISSING_RUSTC >"$$root/sl-no-rustc.log" 2>&1; then \
		echo "ERROR: expected missing rustc in toolchain to fail" >&2; exit 1; \
	fi; \
	grep -q "bin/rustc" "$$root/sl-no-rustc.log"; \
	if PATH="/usr/bin:/bin" cmake -S "$$root/probe-staticlib" -B "$$root/sl-no-cbindgen" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
		-DRUSTAUTO_CBINDGEN="/nonexistent/cbindgen" \
		-DTEST_MODE=MISSING_CBINDGEN >"$$root/sl-no-cbindgen.log" 2>&1; then \
		echo "ERROR: expected invalid RUSTAUTO_CBINDGEN to fail" >&2; exit 1; \
	fi; \
	grep -q "cbindgen" "$$root/sl-no-cbindgen.log"; \
	for spec in \
		"tricore-rustauto.cmake:tc37x:eabi:tricore-tc162-unknown-none-eabi" \
		"tricore-rustauto.cmake:tc49x:eabi:tricore-tc18-unknown-none-eabi" \
		"rh850-rustauto.cmake:rh850g3m:eabi:rh850-g3m-unknown-none-eabi" \
		"rh850-rustauto.cmake:rh850g4mh:eabi:rh850-g4mh-unknown-none-eabi" \
		"rh850-rustauto.cmake:rh850g3m:ccrh:rh850-g3m-unknown-none-ccrh" \
		"rh850-rustauto.cmake:rh850g4mh:ccrh:rh850-g4mh-unknown-none-ccrh"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; abi="$$3"; exp_triple="$$4"; \
		bdir="$$root/sl-ok-$$cpu-$$abi"; log="$$root/sl-ok-$$cpu-$$abi.log"; \
		PATH="$$root/decoy-bin:$$PATH" cmake -S "$$root/probe-staticlib" -B "$$bdir" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
			-DRUSTAUTO_CPU="$$cpu" \
			-DRUSTAUTO_ABI="$$abi" >/dev/null; \
		grep -q "COPTS=-flto=thin" "$$bdir/props.txt"; \
		grep -q "LOPTS=-flto=thin" "$$bdir/props.txt"; \
		if [ "$$abi" = "ccrh" ]; then \
			grep -q -- "-mabi=ccrh" "$$bdir/props.txt"; \
		fi; \
		PATH="$$root/decoy-bin:$$PATH" RUSTAUTO_STATICLIB_LOG="$$log" cmake --build "$$bdir" --target rust_dsp_rustauto_build >/dev/null; \
		grep -q -- "--target $$exp_triple" "$$log"; \
		grep -q -- "\"-C\",\"target-cpu=$$cpu\"" "$$log"; \
		grep -q -- "\"-C\",\"linker-plugin-lto\",\"-C\",\"lto=thin\"" "$$log"; \
		grep -q -- "cbindgen --lang c --output" "$$log"; \
		test -s "$$bdir/rustauto_staticlib/rust_dsp/include/rust_dsp.h"; \
	done; \
	for spec in \
		"eabi:ABI_CCRH:ccrh" \
		"ccrh:ABI_EABI:eabi" \
		"eabi:TARGET_CCRH:ccrh" \
		"ccrh:TARGET_EABI:eabi"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc_abi="$$1"; mode="$$2"; other_abi="$$3"; \
		if cmake -S "$$root/probe-staticlib" -B "$$root/sl-conflict-$$tc_abi-$$mode" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
			-DRUSTAUTO_ABI="$$tc_abi" \
			-DTEST_MODE="$$mode" >"$$root/sl-conflict-$$tc_abi-$$mode.log" 2>&1; then \
			echo "ERROR: expected ABI conflict ($$tc_abi vs $$mode) to fail" >&2; exit 1; \
		fi; \
		grep -q "RUSTAUTO_ABI='$$tc_abi'" "$$root/sl-conflict-$$tc_abi-$$mode.log"; \
		grep -q "$$other_abi" "$$root/sl-conflict-$$tc_abi-$$mode.log"; \
	done; \
	cmake -S "$$root/probe-staticlib" -B "$$root/sl-src" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
		-DRUSTAUTO_CPU="rh850g4mh" \
		-DTEST_MODE=SOURCE_MODE >/dev/null; \
	RUSTAUTO_STATICLIB_LOG="$$root/sl-src.log" cmake --build "$$root/sl-src" --target rust_src_rustauto_build >/dev/null; \
	grep -q -- "--crate-type staticlib" "$$root/sl-src.log"; \
	grep -q -- "--target rh850-g4mh-unknown-none-eabi" "$$root/sl-src.log"; \
	grep -q -- "-C target-cpu=rh850g4mh" "$$root/sl-src.log"; \
	cmake -S "$$root/probe-staticlib" -B "$$root/sl-src-ccrh" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/rh850-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/staticlib-tc" \
		-DRUSTAUTO_CPU="rh850g4mh" \
		-DRUSTAUTO_ABI="ccrh" \
		-DTEST_MODE=SOURCE_MODE >/dev/null; \
	RUSTAUTO_STATICLIB_LOG="$$root/sl-src-ccrh.log" cmake --build "$$root/sl-src-ccrh" --target rust_src_rustauto_build >/dev/null; \
	grep -q -- "--target rh850-g4mh-unknown-none-ccrh" "$$root/sl-src-ccrh.log"

test-cmake-validation-staticlib-py:
	python3 scripts/test-cmake-staticlib.py

test-cmake-validation-clang-tidy:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/clang-tidy"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/standalone-cmake" "$$root/probe-tidy" "$$root/tidy-dir" "$$root/scripts"; \
	cp "$(CURDIR)"/cmake/*.cmake "$$root/standalone-cmake/"; \
	cp -a "$(CURDIR)/cmake/clang-tidy" "$$root/standalone-cmake/clang-tidy"; \
	cp -p "$(CURDIR)/scripts/clang-tidy-report.py" "$$root/scripts/clang-tidy-report.py"; \
	printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_TIDY_LOG:-}" ]; then printf "%%s\\n" "$$*" >> "$$RUSTAUTO_TIDY_LOG"; fi\nexit 0\n' > "$$root/custom-clang-tidy"; \
	chmod +x "$$root/custom-clang-tidy"; \
	cp "$$root/custom-clang-tidy" "$$root/tidy-dir/clang-tidy"; \
	chmod +x "$$root/tidy-dir/clang-tidy"; \
	printf 'int main(void) { return 0; }\n' > "$$root/probe-tidy/main.c"; \
	printf 'int helper(void) { return 42; }\n' > "$$root/probe-tidy/helper.c"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_tidy LANGUAGES C)\ninclude("$${TIDY_MODULE}")\nif(DEFINED TEST_MODE AND (TEST_MODE STREQUAL "MULTI_JOBS" OR TEST_MODE STREQUAL "MULTI_SERIAL" OR TEST_MODE STREQUAL "MULTI_DIRECT" OR TEST_MODE STREQUAL "MULTI_CACHE_JOBS"))\n  add_executable(probe_tidy_app main.c helper.c)\nelse()\n  add_executable(probe_tidy_app main.c)\nendif()\nif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_KW")\n  rustauto_add_clang_tidy(probe_tidy_app PRESETS c11)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MISSING_VAL")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BOTH_PC")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 CONFIG "$${CMAKE_CURRENT_SOURCE_DIR}/main.c")\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_PRESET")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c99)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_JOBS_NEG")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS -1)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "BAD_JOBS_STR")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS abc)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MULTI_JOBS")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS 2 TEXT "$${CMAKE_CURRENT_BINARY_DIR}/tidy.txt" SARIF "$${CMAKE_CURRENT_BINARY_DIR}/tidy.sarif")\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MULTI_SERIAL")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS 1 TEXT "$${CMAKE_CURRENT_BINARY_DIR}/tidy.txt")\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MULTI_DIRECT")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS 2)\nelseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MULTI_CACHE_JOBS")\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 TEXT "$${CMAKE_CURRENT_BINARY_DIR}/tidy.txt")\nelse()\n  rustauto_add_clang_tidy(probe_tidy_app PRESET c11 TEXT "$${CMAKE_CURRENT_BINARY_DIR}/tidy.txt" SARIF "$${CMAKE_CURRENT_BINARY_DIR}/tidy.sarif")\nendif()\n' > "$$root/probe-tidy/CMakeLists.txt"; \
	RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-inrepo" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_CLANG_TIDY:FILEPATH=$$root/custom-clang-tidy" "$$root/tidy-inrepo/CMakeCache.txt"; \
	RUSTAUTO_CLANG_TIDY="$$root/tidy-dir" cmake -S "$$root/probe-tidy" -B "$$root/tidy-dir-build" \
		-DTIDY_MODULE="$$root/standalone-cmake/rustauto-clang-tidy.cmake" >/dev/null; \
	grep -qx "RUSTAUTO_CLANG_TIDY:FILEPATH=$$root/tidy-dir/clang-tidy" "$$root/tidy-dir-build/CMakeCache.txt"; \
	for mode_pat in "BAD_KW:PRESETS" "MISSING_VAL:PRESET" "BOTH_PC:cannot specify both" "BAD_PRESET:c99" "BAD_JOBS_NEG:invalid JOBS" "BAD_JOBS_STR:invalid JOBS"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$mode_pat; IFS="$$old_ifs"; \
		mode="$$1"; pat="$$2"; \
		if RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-$$mode" \
			-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
			-DTEST_MODE="$$mode" >"$$root/tidy-$$mode.log" 2>&1; then \
			echo "ERROR: expected rustauto_add_clang_tidy $$mode to fail" >&2; exit 1; \
		fi; \
		grep -q "$$pat" "$$root/tidy-$$mode.log"; \
	done; \
	if RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-bad-cache-jobs" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
		-DRUSTAUTO_CLANG_TIDY_JOBS=-2 >"$$root/tidy-bad-cache-jobs.log" 2>&1; then \
		echo "ERROR: expected invalid RUSTAUTO_CLANG_TIDY_JOBS to fail" >&2; exit 1; \
	fi; \
	grep -q "invalid JOBS" "$$root/tidy-bad-cache-jobs.log"; \
	RUSTAUTO_TIDY_LOG="$$root/tidy-run.log" cmake --build "$$root/tidy-inrepo" --target probe_tidy_app_clang_tidy >/dev/null; \
	grep -q -- "c11-automotive.clang-tidy" "$$root/tidy-run.log"; \
	grep -q -- "--warnings-as-errors=\*" "$$root/tidy-run.log"; \
	test -f "$$root/tidy-inrepo/tidy.txt"; \
	test -s "$$root/tidy-inrepo/tidy.sarif"; \
	python3 -c 'import json; d=json.load(open("'"$$root"'/tidy-inrepo/tidy.sarif")); assert d["version"]=="2.1.0" and d["runs"][0]["tool"]["driver"]["name"]=="clang-tidy"'; \
	RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-multi-jobs" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
		-DTEST_MODE=MULTI_JOBS >/dev/null; \
	RUSTAUTO_TIDY_LOG="$$root/tidy-multi-jobs.log" cmake --build "$$root/tidy-multi-jobs" --target probe_tidy_app_clang_tidy >/dev/null; \
	test "$$(wc -l < "$$root/tidy-multi-jobs.log")" -eq 2; \
	RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-multi-serial" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
		-DTEST_MODE=MULTI_SERIAL >/dev/null; \
	RUSTAUTO_TIDY_LOG="$$root/tidy-multi-serial.log" cmake --build "$$root/tidy-multi-serial" --target probe_tidy_app_clang_tidy >/dev/null; \
	test "$$(wc -l < "$$root/tidy-multi-serial.log")" -eq 1; \
	RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-multi-direct" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
		-DTEST_MODE=MULTI_DIRECT >/dev/null; \
	RUSTAUTO_TIDY_LOG="$$root/tidy-multi-direct.log" cmake --build "$$root/tidy-multi-direct" --target probe_tidy_app_clang_tidy >/dev/null; \
	test "$$(wc -l < "$$root/tidy-multi-direct.log")" -eq 2; \
	RUSTAUTO_CLANG_TIDY="$$root/custom-clang-tidy" cmake -S "$$root/probe-tidy" -B "$$root/tidy-multi-cache" \
		-DTIDY_MODULE="$(CURDIR)/cmake/rustauto-clang-tidy.cmake" \
		-DTEST_MODE=MULTI_CACHE_JOBS \
		-DRUSTAUTO_CLANG_TIDY_JOBS=1 >/dev/null; \
	RUSTAUTO_TIDY_LOG="$$root/tidy-multi-cache.log" cmake --build "$$root/tidy-multi-cache" --target probe_tidy_app_clang_tidy >/dev/null; \
	test "$$(wc -l < "$$root/tidy-multi-cache.log")" -eq 1; \
	mkdir -p "$$root/mock-tc/bin" "$$root/mock-tc/scripts" "$$root/probe-tidy-cross"; \
	for b in clang clang++ ld.lld; do \
		printf '#!/bin/sh\nexit 0\n' > "$$root/mock-tc/bin/$$b"; \
		chmod +x "$$root/mock-tc/bin/$$b"; \
	done; \
	printf '#!/bin/sh\nif [ -n "$${RUSTAUTO_TIDY_LOG:-}" ]; then printf "%%s\\n" "$$*" >> "$$RUSTAUTO_TIDY_LOG"; fi\nprintf "0 warnings generated.\\n"\nexit 0\n' > "$$root/mock-tc/bin/clang-tidy"; \
	chmod +x "$$root/mock-tc/bin/clang-tidy"; \
	cp -p "$(CURDIR)/scripts/clang-tidy-report.py" "$$root/mock-tc/scripts/clang-tidy-report.py"; \
	cp -a "$(CURDIR)/scripts/rustauto_tools" "$$root/mock-tc/scripts/rustauto_tools"; \
	cp -a "$(CURDIR)/scripts/rustauto_tools" "$$root/scripts/rustauto_tools"; \
	printf 'int main(void) { return 0; }\n' > "$$root/probe-tidy-cross/main.c"; \
	printf 'int helper(void) { return 42; }\n' > "$$root/probe-tidy-cross/helper.c"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(probe_tidy_cross LANGUAGES NONE)\noption(RUSTAUTO_ENABLE_CLANG_TIDY "Enable clang-tidy" OFF)\nadd_custom_target(probe_tidy_app)\nif(RUSTAUTO_ENABLE_CLANG_TIDY)\n  if(DEFINED TEST_MODE AND TEST_MODE STREQUAL "MULTI_DIRECT")\n    rustauto_add_clang_tidy(probe_tidy_app PRESET c11 JOBS 2 SOURCES main.c helper.c)\n  else()\n    rustauto_add_clang_tidy(probe_tidy_app PRESET c11 TEXT "$${CMAKE_CURRENT_BINARY_DIR}/tidy.txt" SARIF "$${CMAKE_CURRENT_BINARY_DIR}/tidy.sarif" SOURCES main.c)\n  endif()\nendif()\n' > "$$root/probe-tidy-cross/CMakeLists.txt"; \
	for tc in tricore-rustauto.cmake rh850-rustauto.cmake; do \
		tag="$${tc%%-*}"; \
		env -u RUSTAUTO_CLANG_TIDY cmake -S "$$root/probe-tidy-cross" -B "$$root/tidy-cross-$$tag" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF \
			-DRUSTAUTO_ENABLE_CLANG_TIDY=ON >/dev/null; \
		grep -qx "RUSTAUTO_CLANG_TIDY:FILEPATH=$$root/mock-tc/bin/clang-tidy" "$$root/tidy-cross-$$tag/CMakeCache.txt"; \
		grep -qx "RUSTAUTO_CLANG_TIDY_REPORT:FILEPATH=$$root/mock-tc/scripts/clang-tidy-report.py" "$$root/tidy-cross-$$tag/CMakeCache.txt"; \
		RUSTAUTO_TIDY_LOG="$$root/tidy-cross-$$tag.log" cmake --build "$$root/tidy-cross-$$tag" --target probe_tidy_app_clang_tidy >/dev/null; \
		grep -q -- "c11-automotive.clang-tidy" "$$root/tidy-cross-$$tag.log"; \
		test -s "$$root/tidy-cross-$$tag/tidy.txt"; \
		test -s "$$root/tidy-cross-$$tag/tidy.sarif"; \
		python3 -c 'import json; d=json.load(open("'"$$root"'/tidy-cross-'"$$tag"'/tidy.sarif")); assert d["version"]=="2.1.0" and d["runs"][0]["tool"]["driver"]["name"]=="clang-tidy"'; \
		env -u RUSTAUTO_CLANG_TIDY cmake -S "$$root/probe-tidy-cross" -B "$$root/tidy-cross-$$tag-multi" \
			-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" \
			-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
			-DRUSTAUTO_SAFETY_CHECK=OFF \
			-DRUSTAUTO_ENABLE_CLANG_TIDY=ON \
			-DTEST_MODE=MULTI_DIRECT >/dev/null; \
		grep -qx "RUSTAUTO_CLANG_TIDY_REPORT:FILEPATH=$$root/mock-tc/scripts/clang-tidy-report.py" "$$root/tidy-cross-$$tag-multi/CMakeCache.txt"; \
		RUSTAUTO_TIDY_LOG="$$root/tidy-cross-$$tag-multi.log" cmake --build "$$root/tidy-cross-$$tag-multi" --target probe_tidy_app_clang_tidy >/dev/null; \
		test "$$(wc -l < "$$root/tidy-cross-$$tag-multi.log")" -eq 2; \
	done; \
	env -u RUSTAUTO_CLANG_TIDY cmake -S "$$root/probe-tidy-cross" -B "$$root/tidy-cross-override" \
		-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
		-DRUSTAUTO_TOOLCHAIN_DIR="$$root/mock-tc" \
		-DRUSTAUTO_SAFETY_CHECK=OFF \
		-DRUSTAUTO_ENABLE_CLANG_TIDY=ON \
		-DRUSTAUTO_CLANG_TIDY_REPORT="$$root/scripts/clang-tidy-report.py" >/dev/null; \
	grep -q "^RUSTAUTO_CLANG_TIDY_REPORT:.*=$$root/scripts/clang-tidy-report.py$$" "$$root/tidy-cross-override/CMakeCache.txt"

test-cmake-validation-space-path:
	@set -e; \
	root="$(CURDIR)/build/cmake-demo/validation/space-path"; \
	rm -rf "$$root"; \
	mkdir -p "$$root/space dir"; \
	printf 'cmake_minimum_required(VERSION 3.20)\nproject(space_probe C)\nadd_library(space_lib STATIC a.c)\n' > "$$root/space dir/CMakeLists.txt"; \
	printf 'int space_fn(int x) { return x + 1; }\n' > "$$root/space dir/a.c"; \
	if [ -d "$(TOOLCHAIN_BIN)" ]; then \
		tc_dir="$$(cd "$(TOOLCHAIN_BIN)/.." && pwd)"; \
		if [ -x "$$tc_dir/bin/clang" ]; then \
			cmake -S "$$root/space dir" -B "$$root/space-build" \
				-DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/tricore-rustauto.cmake" \
				-DRUSTAUTO_TOOLCHAIN_DIR="$$tc_dir" \
				-DRUSTAUTO_CPU=tc37x >/dev/null; \
			cmake --build "$$root/space-build" >/dev/null; \
			test -f "$$root/space-build/libspace_lib.a"; \
		fi; \
	fi

test-cmake-validation: $(CMAKE_VALIDATION_SUBTARGETS) ## Verify CMake toolchain validation and stack-check hardening
	@echo "[cmake-validation] All CMake toolchain, staticlib, stack-check, and clang-tidy validation tests passed."

CMAKE_DEMO_SRCS := $(if $(wildcard examples/cmake-cpp-demo),$(shell find examples/cmake-cpp-demo/src examples/cmake-cpp-demo/CMakeLists.txt -type f 2>/dev/null))
CMAKE_DEMO_SPECS := \
	tc37x:tricore-rustauto.cmake:tc37x:eabi:0x100000 \
	tc49x:tricore-rustauto.cmake:tc49x:eabi:0x80000 \
	rh850g3m:rh850-rustauto.cmake:rh850g3m:eabi:0x101501 \
	rh850g4mh:rh850-rustauto.cmake:rh850g4mh:eabi:0x301501 \
	rh850g3m-ccrh:rh850-rustauto.cmake:rh850g3m:ccrh:0x101501 \
	rh850g4mh-ccrh:rh850-rustauto.cmake:rh850g4mh:ccrh:0x301501

CMAKE_DEMO_ELFS := $(foreach s,$(CMAKE_DEMO_SPECS),build/cmake-demo/$(firstword $(subst :, ,$(s)))/cmake_cpp_demo.elf)

build/cmake-demo/host_dsp_c.o: $(wildcard examples/cmake-cpp-demo/src/dsp_c.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror -c examples/cmake-cpp-demo/src/dsp_c.c -o $@

build/cmake-demo/host_demo: build/cmake-demo/host_dsp_c.o $(wildcard examples/cmake-cpp-demo/src/main.cpp) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -Wall -Werror build/cmake-demo/host_dsp_c.o examples/cmake-cpp-demo/src/main.cpp -lm -o $@

define CMAKE_DEMO_RULE
build/cmake-demo/$(1)/cmake_cpp_demo.elf: $$(STAMP_DIR)/install-toolchain.stamp $$(CMAKE_DEMO_SRCS) $$(wildcard cmake/$(2)) $$(FORCE_PREREQ)
	@rm -rf build/cmake-demo/$(1)
	@mkdir -p build/cmake-demo
	cmake -S examples/cmake-cpp-demo -B build/cmake-demo/$(1) -DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$(2)" -DRUSTAUTO_CPU="$(3)" -DRUSTAUTO_ABI="$(4)" -DCMAKE_BUILD_TYPE=Release >/dev/null
	cmake --build build/cmake-demo/$(1) -j1 >/dev/null
	readelf -h $$@ | grep -q "$(5)"
	$$(LLVM_DWARFDUMP) --verify $$@
	@echo "[cmake-demo] $(3) ($(4), $(5)) built + DWARF OK"
endef
$(foreach s,$(CMAKE_DEMO_SPECS),$(eval $(call CMAKE_DEMO_RULE,$(word 1,$(subst :, ,$(s))),$(word 2,$(subst :, ,$(s))),$(word 3,$(subst :, ,$(s))),$(word 4,$(subst :, ,$(s))),$(word 5,$(subst :, ,$(s))))))

test-cmake-example: install-toolchain test-cmake-validation build/cmake-demo/host_demo $(CMAKE_DEMO_ELFS) ## Verify CMake cross-compilation example
	python3 scripts/run-qemu-check.py "build/cmake-demo/tc37x/cmake_cpp_demo.elf=@exit:build/cmake-demo/host_demo:CMake demo"

LTO_MODES := flto:-flto fltothin:-flto=thin
LTO_C_SPECS := \
	c_tc37:tricore-unknown-none-eabi:tc37x:- \
	c_tc49:tricore-unknown-none-eabi:tc49x:0x80000 \
	c_rh850:rh850-unknown-none-eabi:rh850g4mh:0x301501
LTO_CPP_SPECS := \
	cpp_tc37:tricore-unknown-none-eabi:tc37x:- \
	cpp_rh850:rh850-unknown-none-eabi:rh850g4mh:0x301501
LTO_FFI_SPECS := \
	tc37:tricore-unknown-none-eabi:tc37x:tricore-tc162-unknown-none-eabi:bsp/tricore-tc3xx/qemu-testboard.x:build/bsp/tricore_start_qemu.o:0x100000 \
	rh850:rh850-unknown-none-eabi:rh850g4mh:rh850-g4mh-unknown-none-eabi:bsp/rh850-u2x/memory.x:build/bsp/rh850_start.o:0x301501

LTO_HOST_BINS := build/clang-lto/host_c build/clang-lto/host_cpp build/clang-lto/ffi_host
LTO_C_ELFS := $(foreach m,$(LTO_MODES),$(foreach s,$(LTO_C_SPECS),build/clang-lto/$(word 1,$(subst :, ,$(s)))_$(word 1,$(subst :, ,$(m))).elf))
LTO_CPP_ELFS := $(foreach m,$(LTO_MODES),$(foreach s,$(LTO_CPP_SPECS),build/clang-lto/$(word 1,$(subst :, ,$(s)))_$(word 1,$(subst :, ,$(m))).elf))
LTO_FFI_ELFS := $(foreach s,$(LTO_FFI_SPECS),build/clang-lto/ffi_$(word 1,$(subst :, ,$(s)))_thinlto.elf)
LTO_ELFS := $(LTO_C_ELFS) $(LTO_CPP_ELFS) $(LTO_FFI_ELFS)

build/clang-lto/host_c: $(wildcard tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o $@

build/clang-lto/host_cpp: $(wildcard tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -Wall -Werror tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o $@

build/clang-lto/ffi_host: $(FORCE_PREREQ)
	@mkdir -p $(@D)
	@printf '#include <stdio.h>\n#include <stdint.h>\nint main(void){ uint32_t h=((uint32_t)(9*19+14*7))^0x55AAu; for(uint32_t i=0;i<4u;++i) h=(h<<3)^(h>>2)^(i+11u); printf("%%u\\n",(h%%120u)+9u); return 0; }\n' > build/clang-lto/ffi_host.c
	$(HOST_CC) -O2 build/clang-lto/ffi_host.c -o $@

define LTO_C_RULE
build/clang-lto/$(1)_$(4).elf: $$(STAMP_DIR)/install-toolchain.stamp $$(wildcard tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	$$(TOOLCHAIN_BIN)/clang --target=$(2) -mcpu=$(3) -O2 -g $(5) tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o $$@
$(if $(filter-out -,$(6)),	readelf -h $$@ | grep -q "$(6)")
	$$(LLVM_DWARFDUMP) --verify $$@
endef
$(foreach m,$(LTO_MODES),$(foreach s,$(LTO_C_SPECS),$(eval $(call LTO_C_RULE,$(word 1,$(subst :, ,$(s))),$(word 2,$(subst :, ,$(s))),$(word 3,$(subst :, ,$(s))),$(word 1,$(subst :, ,$(m))),$(word 2,$(subst :, ,$(m))),$(word 4,$(subst :, ,$(s)))))))

define LTO_CPP_RULE
build/clang-lto/$(1)_$(4).elf: $$(STAMP_DIR)/install-toolchain.stamp $$(wildcard tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	$$(TOOLCHAIN_BIN)/clang++ --target=$(2) -mcpu=$(3) -std=c++17 -fno-exceptions -fno-rtti -O2 -g $(5) tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o $$@
$(if $(filter-out -,$(6)),	readelf -h $$@ | grep -q "$(6)")
	$$(LLVM_DWARFDUMP) --verify $$@
endef
$(foreach m,$(LTO_MODES),$(foreach s,$(LTO_CPP_SPECS),$(eval $(call LTO_CPP_RULE,$(word 1,$(subst :, ,$(s))),$(word 2,$(subst :, ,$(s))),$(word 3,$(subst :, ,$(s))),$(word 1,$(subst :, ,$(m))),$(word 2,$(subst :, ,$(m))),$(word 4,$(subst :, ,$(s)))))))

define LTO_FFI_RULE
build/clang-lto/ffi_c_$(1).bc.o: $$(STAMP_DIR)/install-toolchain.stamp $$(wildcard tests/clang/lto/lto_ffi_c.c) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	$$(TOOLCHAIN_BIN)/clang --target=$(2) -mcpu=$(3) -ffreestanding -O2 -g -flto=thin -c tests/clang/lto/lto_ffi_c.c -o $$@

build/clang-lto/ffi_$(1)_thinlto.elf: $$(STAMP_DIR)/install-toolchain.stamp $(6) build/clang-lto/ffi_c_$(1).bc.o $$(wildcard tests/clang/lto/lto_ffi_rust.rs $(5)) $$(FORCE_PREREQ)
	@mkdir -p $$(@D)
	$$(call RUSTC_TC_NOSTD,$(4)) -O -g -C linker-plugin-lto -C lto=thin -C link-arg=-T$(5) -C link-arg=$(6) -C link-arg=build/clang-lto/ffi_c_$(1).bc.o tests/clang/lto/lto_ffi_rust.rs -o $$@
	readelf -h $$@ | grep -q "$(7)"
	$$(LLVM_DWARFDUMP) --verify $$@
endef
$(foreach s,$(LTO_FFI_SPECS),$(eval $(call LTO_FFI_RULE,$(word 1,$(subst :, ,$(s))),$(word 2,$(subst :, ,$(s))),$(word 3,$(subst :, ,$(s))),$(word 4,$(subst :, ,$(s))),$(word 5,$(subst :, ,$(s))),$(word 6,$(subst :, ,$(s))),$(word 7,$(subst :, ,$(s))))))

test-lto: install-toolchain $(LTO_ELFS) $(LTO_HOST_BINS) ## Verify Full LTO, ThinLTO, and cross-lang ThinLTO
	python3 scripts/run-qemu-check.py \
		"build/clang-lto/c_tc37_flto.elf=@exit:build/clang-lto/host_c:C11 Full LTO" \
		"build/clang-lto/c_tc37_fltothin.elf=@exit:build/clang-lto/host_c:C11 ThinLTO" \
		"build/clang-lto/cpp_tc37_flto.elf=@exit:build/clang-lto/host_cpp:C++17 Full LTO" \
		"build/clang-lto/cpp_tc37_fltothin.elf=@exit:build/clang-lto/host_cpp:C++17 ThinLTO" \
		"build/clang-lto/ffi_tc37_thinlto.elf=@build/clang-lto/ffi_host:Cross-lang Rust+C ThinLTO"
	@echo "LTO verification (Full LTO, ThinLTO, cross-language Rust+C ThinLTO) passed."

test-c-fuzz: install-toolchain ## Run C differential fuzzing on QEMU
	HOST_CC="$(HOST_CC)" python3 scripts/c-fuzz-qemu.py --count $(or $(FUZZ_COUNT),100) --seed $(or $(FUZZ_SEED),20261223)

test-installed-c-ffi: install-toolchain build/bsp/tricore_start_qemu.o build/bsp/rh850_start.o ## Verify C/C++17 & FFI with installed toolchain
	@mkdir -p build/clang-installed
	@res_dir="$$($(TOOLCHAIN_BIN)/clang -print-resource-dir)"; \
	case "$$res_dir" in \
		"$(CURDIR)/build/toolchain/lib/clang/22") echo "Installed clang resource dir OK: $$res_dir" ;; \
		*) echo "ERROR: unexpected clang resource dir: $$res_dir" >&2; exit 1 ;; \
	esac
	$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -Wall -Werror -c tests/clang/ffi_c_side.c -o build/clang-installed/ffi_c_tc37.o
	$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -Wall -Werror -c tests/clang/ffi_c_side.c -o build/clang-installed/ffi_c_rh850.o
	$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -Wall -Werror -c tests/lit/Clang/freestanding-headers.c -o build/clang-installed/headers_tc37.o
	$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -Wall -Werror -c tests/lit/Clang/freestanding-headers.c -o build/clang-installed/headers_rh850.o
	$(TOOLCHAIN_BIN)/clang++ --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang-installed/cpp_tc49.o
	$(TOOLCHAIN_BIN)/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -Wall -Werror -c tests/clang/cpp_freestanding.cpp -o build/clang-installed/cpp_rh850.o
	readelf -s build/clang-installed/cpp_tc49.o | grep -q " cpp_entry$$" && readelf -s build/clang-installed/cpp_rh850.o | grep -q " cpp_entry$$"
	$(call RUSTC_TC_NOSTD,tricore-tc162-unknown-none-eabi) -g -O -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang-installed/ffi_c_tc37.o tests/clang/ffi_rust_side.rs -o build/clang-installed/ffi_tc37.elf
	$(call RUSTC_TC_NOSTD,rh850-g4mh-unknown-none-eabi) -g -O -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang-installed/ffi_c_rh850.o tests/clang/ffi_rust_side.rs -o build/clang-installed/ffi_rh850.elf
	readelf -h build/clang-installed/ffi_tc37.elf | grep -q "0x100000" && readelf -h build/clang-installed/ffi_rh850.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang-installed/ffi_tc37.elf && $(LLVM_DWARFDUMP) --verify build/clang-installed/ffi_rh850.elf
	python3 scripts/run-qemu-check.py "build/clang-installed/ffi_tc37.elf=335:Installed toolchain C<->Rust FFI"
	@echo "Installed toolchain C/C++17 & FFI tests passed."
