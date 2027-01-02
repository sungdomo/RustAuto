##@ Cargo Examples, Packaging & Qualification Suites

.PHONY: test-cargo-example test-cargo-std-example test-cargo-c-ffi test-cargo-multicore \
	package-release package-toolchain test-package-standalone test-release-tarball \
	test-stack-analyzer stack-check \
	bench-vendor bench-vendor-hil test-vendor-abi test-vendor-abi-hil \
	test-illd-interop test-illd-interop-hil test-mcdc test-mcdc-hil

CARGO_NOSTD_DEMO_SRCS := $(if $(wildcard examples/cargo-nostd-demo),$(shell find examples/cargo-nostd-demo crates/rustauto-cc -type f 2>/dev/null))
CARGO_STD_DEMO_SRCS := $(if $(wildcard examples/cargo-std-demo),$(shell find examples/cargo-std-demo -type f 2>/dev/null))
CARGO_C_FFI_DEMO_SRCS := $(if $(wildcard examples/cargo-c-ffi-demo),$(shell find examples/cargo-c-ffi-demo crates/rustauto-cc -type f 2>/dev/null))
CARGO_MULTICORE_DEMO_SRCS := $(if $(wildcard examples/cargo-multicore-demo),$(shell find examples/cargo-multicore-demo -type f 2>/dev/null))

CARGO_EXAMPLE_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/cargo-example/$(t)/release/cargo-nostd-demo)
CARGO_STD_EXAMPLE_ELFS := $(foreach t,$(STD_SYSROOT_TARGETS),build/cargo-std-example/$(t)/release/cargo-std-demo)
CARGO_C_FFI_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/cargo-c-ffi/$(t)/release/cargo-c-ffi-demo)
CARGO_MULTICORE_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/cargo-multicore/$(t)/release/cargo-multicore-demo)

define BUILD_CARGO_DEMO_TARGET
	@mkdir -p $(@D)
	@set -e; t="$(2)"; \
	case "$$t" in \
		tricore-tc162-*) mach="Siemens Tricore"; ef="0x100000" ;; \
		tricore-tc18-*) mach="Siemens Tricore"; ef="0x80000" ;; \
		rh850-g3m-*) mach="Renesas V850 (using RH850 ABI)"; ef="0x101501" ;; \
		rh850-g4mh-*) mach="Renesas V850 (using RH850 ABI)"; ef="0x301501" ;; \
		*) echo "ERROR: unknown Cargo demo target $$t" >&2; exit 1 ;; \
	esac; \
	tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	mkdir -p "$$tmp/examples" "$$tmp/crates"; \
	cp -a examples/$(1) "$$tmp/examples/$(1)"; \
	cp -a crates/rustauto-cc "$$tmp/crates/rustauto-cc"; \
	target_dir="$(CURDIR)/build/$(3)/.target/$$t"; \
	(cd "$$tmp/examples/$(1)" && env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
		PATH="$(CURDIR)/$(TOOLCHAIN_BIN):$(PATH)" \
		CARGO_TARGET_DIR="$$target_dir" \
		"$(CURDIR)/$(TOOLCHAIN_BIN)/cargo" build --offline --release --target "$$t"); \
	elf="$$target_dir/$$t/release/$(1)"; \
	readelf -h "$$elf" | grep -q "$$mach" && readelf -h "$$elf" | grep -q "$$ef"; \
	$(4) \
	$(LLVM_DWARFDUMP) --verify "$$elf"; \
	cp -f "$$elf" "$@"
endef

$(CARGO_EXAMPLE_ELFS): build/cargo-example/%/release/cargo-nostd-demo: $(STAMP_DIR)/install-toolchain.stamp $(CARGO_NOSTD_DEMO_SRCS) $(FORCE_PREREQ)
	$(call BUILD_CARGO_DEMO_TARGET,cargo-nostd-demo,$*,cargo-example,if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; fi;)

$(CARGO_STD_EXAMPLE_ELFS): build/cargo-std-example/%/release/cargo-std-demo: $(STAMP_DIR)/install-toolchain.stamp $(CARGO_STD_DEMO_SRCS) $(FORCE_PREREQ)
	$(call BUILD_CARGO_DEMO_TARGET,cargo-std-demo,$*,cargo-std-example,readelf -S "$$elf" | grep -q "\.eh_frame" && readelf -S "$$elf" | grep -q "\.gcc_except_table";)

$(CARGO_C_FFI_ELFS): build/cargo-c-ffi/%/release/cargo-c-ffi-demo: $(STAMP_DIR)/install-toolchain.stamp $(CARGO_C_FFI_DEMO_SRCS) $(FORCE_PREREQ)
	$(call BUILD_CARGO_DEMO_TARGET,cargo-c-ffi-demo,$*,cargo-c-ffi,if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; fi;)

$(CARGO_MULTICORE_ELFS): build/cargo-multicore/%/release/cargo-multicore-demo: $(STAMP_DIR)/install-toolchain.stamp $(CARGO_MULTICORE_DEMO_SRCS) $(FORCE_PREREQ)
	$(call BUILD_CARGO_DEMO_TARGET,cargo-multicore-demo,$*,cargo-multicore,if [ "$${t#tricore-tc18-}" != "$$t" ]; then readelf -S "$$elf" | grep -q "\.dlmu_bss_tc0" && readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; elif [ "$${t#tricore-}" != "$$t" ]; then readelf -S "$$elf" | grep -q "\.dlmu_bss_tc0"; else readelf -S "$$elf" | grep -q "\.shared_bss"; fi;)

test-cargo-example: install-toolchain $(CARGO_EXAMPLE_ELFS) ## Verify turnkey standalone Cargo #![no_std] demo
	@mkdir -p build/validation
	cp -f build/cargo-example/tricore-tc162-unknown-none-eabi/release/cargo-nostd-demo build/validation/cargo_nostd_demo.tricore.elf
	cp -f build/cargo-example/rh850-g4mh-unknown-none-eabi/release/cargo-nostd-demo build/validation/cargo_nostd_demo.rh850.elf
	@echo "Turnkey standalone Cargo #![no_std] builds passed for all 6 TriCore and RH850 targets."

test-cargo-std-example: install-toolchain $(CARGO_STD_EXAMPLE_ELFS) ## Verify turnkey Cargo std+unwind demo
	@mkdir -p build/rustc-std
	python3 scripts/run-qemu-check.py "build/cargo-std-example/tricore-tc162-unknown-rustauto-eabi/release/cargo-std-demo=66:Turnkey Cargo std+unwind"

test-cargo-c-ffi: install-toolchain $(CARGO_C_FFI_ELFS) ## Verify Cargo mixed Rust+C+C++17 FFI demo
	@mkdir -p build/validation
	cp -f build/cargo-c-ffi/tricore-tc162-unknown-none-eabi/release/cargo-c-ffi-demo build/validation/cargo_c_ffi.tricore.elf
	cp -f build/cargo-c-ffi/rh850-g4mh-unknown-none-eabi/release/cargo-c-ffi-demo build/validation/cargo_c_ffi.rh850.elf
	python3 scripts/run-qemu-check.py "build/validation/cargo_c_ffi.tricore.elf=182:Cargo mixed Rust+C+C++17 FFI"

test-cargo-multicore: install-toolchain $(CARGO_MULTICORE_ELFS) ## Verify Cargo multi-core SMP demo across all 6 TriCore and RH850 targets
	@echo "Turnkey Cargo multi-core SMP builds passed for all 6 TriCore and RH850 targets."

package-release: build-sysroot ## Package reproducible release tarball + standalone SBOM + SHA-256
	RUSTAUTO_VERSION="$(RUSTAUTO_VERSION)" bash scripts/package-release.sh \
		--sbom-out build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.spdx.json \
		build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz \
		build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	cmp -s build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz \
		build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	(cd build/release && sha256sum rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz > rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.tar.gz.sha256)
	(cd build/release && sha256sum rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.spdx.json > rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.spdx.json.sha256)
	rm -f build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64.verify.tar.gz
	@echo "Reproducible release archive and standalone SBOM verified via cmp -s and SHA-256."

package-toolchain: install-toolchain build-safety-tools build-sysroot build-atomic64 build-rh850-hal build-tricore-hal build-c-runtime build/bsp/tricore_start_qemu.o build/bsp/rh850_start.o ## Package self-contained toolchain tarball + SHA-256
	RUSTAUTO_VERSION="$(RUSTAUTO_VERSION)" bash scripts/package-release.sh --with-toolchain \
		build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz
	(cd build/release && sha256sum rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz > rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz.sha256)
	@echo "Self-contained toolchain tarball built."

PACKAGE_STANDALONE_STAMP := build/package-standalone/.unpacked.stamp
PACKAGE_STANDALONE_UNPACK_DIR := build/package-standalone/unpacked
PACKAGE_STANDALONE_PKG_DIR := $(PACKAGE_STANDALONE_UNPACK_DIR)/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64
PACKAGE_STANDALONE_NOSTD_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/package-standalone/cargo-nostd-demo/$(t)/release/cargo-nostd-demo)
PACKAGE_STANDALONE_C_FFI_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/package-standalone/cargo-c-ffi-demo/$(t)/release/cargo-c-ffi-demo)
PACKAGE_STANDALONE_MULTICORE_ELFS := $(foreach t,$(SYSROOT_TARGETS),build/package-standalone/cargo-multicore-demo/$(t)/release/cargo-multicore-demo)
PACKAGE_STANDALONE_STD_ELFS := $(foreach t,$(STD_SYSROOT_TARGETS),build/package-standalone/cargo-std-demo/$(t)/release/cargo-std-demo)
PACKAGE_STANDALONE_ELFS := $(PACKAGE_STANDALONE_NOSTD_ELFS) $(PACKAGE_STANDALONE_C_FFI_ELFS) $(PACKAGE_STANDALONE_MULTICORE_ELFS) $(PACKAGE_STANDALONE_STD_ELFS)

$(PACKAGE_STANDALONE_STAMP): package-toolchain $(FORCE_PREREQ)
	@rm -rf $(PACKAGE_STANDALONE_UNPACK_DIR)
	@mkdir -p $(PACKAGE_STANDALONE_UNPACK_DIR)
	tar -xzf build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz -C $(PACKAGE_STANDALONE_UNPACK_DIR)
	@touch $@

define BUILD_PACKAGE_STANDALONE_TARGET
	@mkdir -p $(@D)
	@set -e; t="$(2)"; \
	pkg_dir="$(CURDIR)/$(PACKAGE_STANDALONE_PKG_DIR)"; \
	tc_bin="$$pkg_dir/toolchain/bin"; \
	tc_cargo="$$tc_bin/cargo"; \
	tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	mkdir -p "$$tmp/examples" "$$tmp/crates"; \
	cp -a "$$pkg_dir/examples/$(1)" "$$tmp/examples/$(1)"; \
	cp -a "$$pkg_dir/crates/rustauto-cc" "$$tmp/crates/rustauto-cc"; \
	target_dir="$(CURDIR)/build/package-standalone/.target/$(1)/$$t"; \
	(cd "$$tmp/examples/$(1)" && env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
		PATH="$$tc_bin:$(PATH)" \
		CARGO_TARGET_DIR="$$target_dir" \
		"$$tc_cargo" build --offline --release --target "$$t"); \
	elf="$$target_dir/$$t/release/$(1)"; \
	$(3) \
	$(LLVM_DWARFDUMP) --verify "$$elf"; \
	cp -f "$$elf" "$@"
endef

$(PACKAGE_STANDALONE_NOSTD_ELFS): build/package-standalone/cargo-nostd-demo/%/release/cargo-nostd-demo: $(PACKAGE_STANDALONE_STAMP) $(FORCE_PREREQ)
	$(call BUILD_PACKAGE_STANDALONE_TARGET,cargo-nostd-demo,$*,if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; fi;)

$(PACKAGE_STANDALONE_C_FFI_ELFS): build/package-standalone/cargo-c-ffi-demo/%/release/cargo-c-ffi-demo: $(PACKAGE_STANDALONE_STAMP) $(FORCE_PREREQ)
	$(call BUILD_PACKAGE_STANDALONE_TARGET,cargo-c-ffi-demo,$*,if [ "$$t" = "tricore-tc18-unknown-none-eabi" ]; then readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; fi;)

$(PACKAGE_STANDALONE_MULTICORE_ELFS): build/package-standalone/cargo-multicore-demo/%/release/cargo-multicore-demo: $(PACKAGE_STANDALONE_STAMP) $(FORCE_PREREQ)
	$(call BUILD_PACKAGE_STANDALONE_TARGET,cargo-multicore-demo,$*,if [ "$${t#tricore-tc18-}" != "$$t" ]; then readelf -S "$$elf" | grep -q "\.dlmu_bss_tc0" && readelf -S "$$elf" | grep -q " 7000" && ! readelf -S "$$elf" | grep -q " d000"; elif [ "$${t#tricore-}" != "$$t" ]; then readelf -S "$$elf" | grep -q "\.dlmu_bss_tc0"; else readelf -S "$$elf" | grep -q "\.shared_bss"; fi;)

$(PACKAGE_STANDALONE_STD_ELFS): build/package-standalone/cargo-std-demo/%/release/cargo-std-demo: $(PACKAGE_STANDALONE_STAMP) $(FORCE_PREREQ)
	$(call BUILD_PACKAGE_STANDALONE_TARGET,cargo-std-demo,$*,)

test-package-standalone: package-toolchain $(PACKAGE_STANDALONE_ELFS) ## Verify Cargo demos build offline from release tarball
	@echo "Standalone release tarball Cargo example builds passed for all 4 demos across all targets."

test-release-tarball: package-toolchain ## Verify release tarball integrity and installer
	bash scripts/test-release-tarball.sh build/release/rustauto-$(RUSTAUTO_VERSION)-linux-x86_64-full.tar.gz

bench-vendor: install-toolchain ## Run vendor compiler benchmark (host-only)
	python3 scripts/bench-vendor.py --skip-hil

bench-vendor-hil: check-hil-env install-toolchain ## Run vendor compiler benchmark on TC4D9XP HIL
	$(HIL_PYTHON) scripts/bench-vendor.py --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-vendor-abi: install-toolchain ## Verify vendor ABI interop (host-only)
	python3 scripts/test-vendor-abi.py

test-vendor-abi-hil: check-hil-env install-toolchain ## Verify vendor ABI interop on TC4D9XP HIL
	$(HIL_PYTHON) scripts/test-vendor-abi.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-illd-interop: install-toolchain ## Verify AURIX iLLD / LSL linker interop (host-only)
	python3 scripts/test-illd-interop.py

test-illd-interop-hil: check-hil-env install-toolchain ## Verify AURIX iLLD interop on TC4D9XP HIL
	$(HIL_PYTHON) scripts/test-illd-interop.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-mcdc: install-toolchain ## Run MC/DC coverage verification (QEMU)
	python3 scripts/test-mcdc.py

test-mcdc-hil: check-hil-env install-toolchain ## Run MC/DC coverage verification on TC4D9XP HIL
	$(HIL_PYTHON) scripts/test-mcdc.py --hil --workspace "$(WINIDEA_WORKSPACE)" --reboot-flash

test-stack-analyzer: install-toolchain build-safety-tools ## Verify static stack-usage & call-graph analyzer
	@mkdir -p build/stack-analyzer
	$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g -ffreestanding -fno-builtin -fstack-size-section -c tests/stack-analyzer/stack_test.c -o build/stack-analyzer/tc_stack.o
	$(TOOLCHAIN_BIN)/clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -g -ffreestanding -fno-builtin -c tests/stack-analyzer/no_stack_size.c -o build/stack-analyzer/tc_nosize.o
	$(LLVM_MC) -triple=tricore-unknown-none-eabi -mcpu=tc49x -I . -I bsp/common -filetype=obj bsp/tricore-tc4xx/start_ram.s -o build/stack-analyzer/tc_start.o
	$(LLD) -flavor gnu -T bsp/tricore-tc4xx/ram-hil.x build/stack-analyzer/tc_start.o build/stack-analyzer/tc_stack.o build/stack-analyzer/tc_nosize.o -o build/stack-analyzer/tc_stack.elf
	target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --config tests/stack-analyzer/config_tc.json --json --dot build/stack-analyzer/tc_stack.dot > build/stack-analyzer/tc_report.json
	python3 -c 'import json; d=json.load(open("build/stack-analyzer/tc_report.json")); assert d["functions"]["disasm_leaf"]["stack_size_source"]=="disasm" and d["functions"]["disasm_leaf"]["frame_bytes"]>0 and len(d["isr_preemption_levels"])==2 and d["system_worst_stack_bytes"]>d["entries"][0]["worst_stack_bytes"] and d["system_worst_csa_frames"]>d["entries"][0]["worst_csa_frames"]; print("TC report OK:", d["system_worst_stack_bytes"], "B,", d["system_worst_csa_frames"], "CSA")'
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --config tests/stack-analyzer/config_tc.json --max-stack 16 >/dev/null 2>&1
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/tc_stack.elf --entry rust_main --isr isr_low:2 --isr isr_fast:8 --strict >/dev/null 2>&1
	$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g -ffreestanding -fno-builtin -fstack-size-section -c tests/stack-analyzer/stack_test.c -o build/stack-analyzer/rh_stack.o
	$(TOOLCHAIN_BIN)/clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -g -ffreestanding -fno-builtin -c tests/stack-analyzer/no_stack_size.c -o build/stack-analyzer/rh_nosize.o
	$(LLVM_MC) -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -I . -I bsp/common -filetype=obj bsp/rh850-u2x/start.s -o build/stack-analyzer/rh_start.o
	$(LLD) -flavor gnu -T bsp/rh850-u2x/memory.x build/stack-analyzer/rh_start.o build/stack-analyzer/rh_stack.o build/stack-analyzer/rh_nosize.o -o build/stack-analyzer/rh_stack.elf
	target/release/rustauto-stack-analyzer build/stack-analyzer/rh_stack.elf --config tests/stack-analyzer/config_rh.json --json --dot build/stack-analyzer/rh_stack.dot > build/stack-analyzer/rh_report.json
	python3 -c 'import json; d=json.load(open("build/stack-analyzer/rh_report.json")); assert d["functions"]["disasm_leaf"]["stack_size_source"]=="disasm" and d["functions"]["disasm_leaf"]["frame_bytes"]>0 and len(d["isr_preemption_levels"])==2 and d["system_worst_stack_bytes"]>d["entries"][0]["worst_stack_bytes"]; print("RH report OK:", d["system_worst_stack_bytes"], "B")'
	@! target/release/rustauto-stack-analyzer build/stack-analyzer/rh_stack.elf --config tests/stack-analyzer/config_rh.json --max-stack 16 >/dev/null 2>&1
	@echo "Static stack-usage & call-graph analyzer tests passed (TriCore + RH850)."

stack-check: ## Post-link strict stack check (ELF=path/to/app.elf)
	@test -n "$(ELF)" || (echo "Usage: make stack-check ELF=<path/to/firmware.elf> [STACK_CONFIG=...] [STACK_CSV=...] [STACK_SARIF=...]" >&2; exit 2)
	RUSTAUTO_STACK_CONFIG="$(STACK_CONFIG)" RUSTAUTO_STACK_CSV="$(STACK_CSV)" \
		RUSTAUTO_STACK_SARIF="$(STACK_SARIF)" RUSTAUTO_STACK_ARGS="$(STACK_ARGS)" \
		bash scripts/cargo-stack-check.sh "$(ELF)"
