##@ Clang, C/C++, Examples & Fuzz Verification

.PHONY: test-lit test-clang test-c-ffi test-c-diff test-standalone-c test-startup-parity test-cmake-example \
	test-lto test-c-fuzz test-installed-c-ffi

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
	@echo "C <-> Rust FFI tests passed (TriCore QEMU + RH850 ELF/DWARF)."

test-c-diff: build-c-runtime ## Run C differential tests on QEMU
	python3 scripts/c-differential-qemu.py

test-standalone-c: install-toolchain ## Verify standalone C11/C++17 apps and exceptions
	TOOLCHAIN_BIN="$(TOOLCHAIN_BIN)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" LLVM_NM="$(LLVM_NM)" \
		LLVM_DWARFDUMP="$(LLVM_DWARFDUMP)" python3 scripts/test-standalone-c.py

test-startup-parity: build-c-runtime ## Verify TriCore & RH850 startup/linker parity and --defsym/weak overrides
	LLVM_MC="$(LLVM_MC)" LLD="$(LLD)" LLVM_OBJDUMP="$(LLVM_OBJDUMP)" \
		python3 scripts/test-startup-parity.py

test-cmake-example: install-toolchain ## Verify CMake cross-compilation example
	@mkdir -p build/cmake-demo
	cc -O2 -Wall -Werror -c examples/cmake-cpp-demo/src/dsp_c.c -o build/cmake-demo/host_dsp_c.o
	c++ -std=c++17 -O2 -Wall -Werror build/cmake-demo/host_dsp_c.o examples/cmake-cpp-demo/src/main.cpp -lm -o build/cmake-demo/host_demo
	@set -e; \
	for spec in "tricore-rustauto.cmake:tc37x:0x100000" "tricore-rustauto.cmake:tc49x:0x80000" "rh850-rustauto.cmake:rh850g3m:0x101501" "rh850-rustauto.cmake:rh850g4mh:0x301501"; do \
		old_ifs="$$IFS"; IFS=:; set -- $$spec; IFS="$$old_ifs"; \
		tc="$$1"; cpu="$$2"; ef="$$3"; \
		bdir="build/cmake-demo/$$cpu"; rm -rf "$$bdir"; \
		cmake -S examples/cmake-cpp-demo -B "$$bdir" -DCMAKE_TOOLCHAIN_FILE="$(CURDIR)/cmake/$$tc" -DRUSTAUTO_CPU="$$cpu" -DCMAKE_BUILD_TYPE=Release >/dev/null; \
		cmake --build "$$bdir" -j$$(nproc) >/dev/null; \
		readelf -h "$$bdir/cmake_cpp_demo.elf" | grep -q "$$ef"; \
		$(LLVM_DWARFDUMP) --verify "$$bdir/cmake_cpp_demo.elf"; \
		echo "[cmake-demo] $$cpu ($$ef) built + DWARF OK"; \
	done
	python3 scripts/run-qemu-check.py "build/cmake-demo/tc37x/cmake_cpp_demo.elf=@exit:build/cmake-demo/host_demo:CMake demo"

test-lto: test-link install-toolchain build/bsp/tricore_start_qemu.o build/bsp/rh850_start.o ## Verify Full LTO, ThinLTO, and cross-lang ThinLTO
	@mkdir -p build/clang-lto
	cc -O2 -Wall -Werror tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/host_c
	c++ -std=c++17 -O2 -Wall -Werror tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/host_cpp
	@set -e; \
	for mode in "-flto" "-flto=thin"; do \
		tag=$$(echo "$$mode" | tr -d -- '-='); \
		$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_tc37_$$tag.elf; \
		$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_tc49_$$tag.elf; \
		$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g $$mode tests/clang/lto/lto_c_lib.c tests/clang/lto/lto_c_main.c -o build/clang-lto/c_rh850_$$tag.elf; \
		$(TOOLCHAIN_BIN)/clang++ --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c++17 -fno-exceptions -fno-rtti -O2 -g $$mode tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/cpp_tc37_$$tag.elf; \
		$(TOOLCHAIN_BIN)/clang++ --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -fno-exceptions -fno-rtti -O2 -g $$mode tests/clang/lto/lto_cpp_lib.cpp tests/clang/lto/lto_cpp_main.cpp -o build/clang-lto/cpp_rh850_$$tag.elf; \
		readelf -h build/clang-lto/c_tc49_$$tag.elf | grep -q "0x80000"; \
		readelf -h build/clang-lto/c_rh850_$$tag.elf | grep -q "0x301501"; \
		readelf -h build/clang-lto/cpp_rh850_$$tag.elf | grep -q "0x301501"; \
		for e in c_tc37 c_tc49 c_rh850 cpp_tc37 cpp_rh850; do $(LLVM_DWARFDUMP) --verify build/clang-lto/$${e}_$$tag.elf; done; \
	done
	$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -g -flto=thin -c tests/clang/lto/lto_ffi_c.c -o build/clang-lto/ffi_c_tc37.bc.o
	$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -g -flto=thin -c tests/clang/lto/lto_ffi_c.c -o build/clang-lto/ffi_c_rh850.bc.o
	$(call RUSTC_TC_NOSTD,tricore-tc162-unknown-none-eabi) -O -g -C linker-plugin-lto -C lto=thin -C link-arg=-Tbsp/tricore-tc3xx/qemu-testboard.x -C link-arg=build/bsp/tricore_start_qemu.o -C link-arg=build/clang-lto/ffi_c_tc37.bc.o tests/clang/lto/lto_ffi_rust.rs -o build/clang-lto/ffi_tc37_thinlto.elf
	$(call RUSTC_TC_NOSTD,rh850-g4mh-unknown-none-eabi) -O -g -C linker-plugin-lto -C lto=thin -C link-arg=-Tbsp/rh850-u2x/memory.x -C link-arg=build/bsp/rh850_start.o -C link-arg=build/clang-lto/ffi_c_rh850.bc.o tests/clang/lto/lto_ffi_rust.rs -o build/clang-lto/ffi_rh850_thinlto.elf
	readelf -h build/clang-lto/ffi_tc37_thinlto.elf | grep -q "0x100000" && readelf -h build/clang-lto/ffi_rh850_thinlto.elf | grep -q "0x301501"
	$(LLVM_DWARFDUMP) --verify build/clang-lto/ffi_tc37_thinlto.elf && $(LLVM_DWARFDUMP) --verify build/clang-lto/ffi_rh850_thinlto.elf
	@printf '#include <stdio.h>\n#include <stdint.h>\nint main(void){ uint32_t h=((uint32_t)(9*19+14*7))^0x55AAu; for(uint32_t i=0;i<4u;++i) h=(h<<3)^(h>>2)^(i+11u); printf("%%u\\n",(h%%120u)+9u); return 0; }\n' > build/clang-lto/ffi_host.c
	cc -O2 build/clang-lto/ffi_host.c -o build/clang-lto/ffi_host
	python3 scripts/run-qemu-check.py \
		"build/clang-lto/c_tc37_flto.elf=@exit:build/clang-lto/host_c:C11 Full LTO" \
		"build/clang-lto/c_tc37_fltothin.elf=@exit:build/clang-lto/host_c:C11 ThinLTO" \
		"build/clang-lto/cpp_tc37_flto.elf=@exit:build/clang-lto/host_cpp:C++17 Full LTO" \
		"build/clang-lto/cpp_tc37_fltothin.elf=@exit:build/clang-lto/host_cpp:C++17 ThinLTO" \
		"build/clang-lto/ffi_tc37_thinlto.elf=@build/clang-lto/ffi_host:Cross-lang Rust+C ThinLTO"
	@echo "LTO verification (Full LTO, ThinLTO, cross-language Rust+C ThinLTO) passed."

test-c-fuzz: install-toolchain ## Run C differential fuzzing on QEMU
	python3 scripts/c-fuzz-qemu.py --count $(or $(FUZZ_COUNT),100) --seed $(or $(FUZZ_SEED),20261223)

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
