# RustAuto modular Makefile (split into mk/*.mk fragments).

include mk/common.mk
.DELETE_ON_ERROR:

##@ Core & Environment

.PHONY: all force-rebuild help check-env check-patches check-specs check-docs check-examples \
	generate-targets check-targets update-patches fmt fmt-check lint \
	test-c-runtime-host test-python-host test qemu-smoke clean-tests clean distclean

all: check-env check-patches check-targets check-specs check-docs check-examples verify-tblgen test ## Run core host checks, TableGen, and workspace tests

force-rebuild:

help: ## Show this target and variable summary
	@awk 'BEGIN {FS = ":.*## "} \
		/^##@/ { printf "\n%s:\n", substr($$0, 5); next } \
		/^[A-Za-z0-9_.-]+:.*## / { printf "  %-24s %s\n", $$1, $$2 }' \
		Makefile mk/*.mk
	@echo ""
	@echo "Override Variables:"
	@echo "  HOST_CC            Host C compiler (default: $(HOST_CC))"
	@echo "  CARGO / RUSTC      Host cargo/rustc (default: PATH lookup, fallback ~/.cargo/bin)"
	@echo "  RUFF / SHELLCHECK  Python/shell linters (default: $(RUFF), $(SHELLCHECK))"
	@echo "  RUSTAUTO_VERSION   Release archive version (default: $(RUSTAUTO_VERSION))"
	@echo "  FORCE              Set to 1/true/yes to force rebuild (default: $(FORCE))"
	@echo "  RUSTC_STAGE1       Stage-1 rustc binary (default: $(RUSTC_STAGE1))"
	@echo "  LLC / LLD / CLANG_CC / LLVM_MC / LLVM_OBJDUMP / LLVM_NM / LLVM_DWARFDUMP"
	@echo "  LLVM_TBLGEN / LLVM_INC / LLVM_LIT / TOOLCHAIN_BIN"
	@echo "  HIL_PYTHON         Python with isystem.connect (default: $(HIL_PYTHON))"
	@echo "  WINIDEA_WORKSPACE  TC4D9 winIDEA workspace (default: $(WINIDEA_WORKSPACE))"
	@echo "  HIL_ARGS           Extra TC4D9 HIL args (default: $(HIL_ARGS))"
	@echo "  RH850_HIL_BACKEND  dry-run|winidea|gdb (default: $(RH850_HIL_BACKEND))"
	@echo "  FUZZ_COUNT / FUZZ_SEED (defaults: $(FUZZ_COUNT) / $(FUZZ_SEED))"
	@echo "  RUST_FUZZ_COUNT / RUST_FUZZ_SEED / RUSTLANTIS_BIN (defaults: $(RUST_FUZZ_COUNT) / $(RUST_FUZZ_SEED) / unset)"
	@echo "  QUAL_JOBS          Per-runner worker budget for qualification targets (default: unset -> runner default)"
	@echo "  ELF / STACK_CONFIG / STACK_CSV / STACK_SARIF / STACK_ARGS (for stack-check)"

STANDALONE_CARGO_MANIFESTS := \
	crates/rustauto-atomic64/Cargo.toml \
	crates/rustauto-rh850/Cargo.toml \
	crates/rustauto-tricore/Cargo.toml \
	examples/cargo-c-ffi-demo/Cargo.toml \
	examples/cargo-multicore-demo/Cargo.toml \
	examples/cargo-nostd-demo/Cargo.toml \
	examples/cargo-std-demo/Cargo.toml \
	examples/cmake-cpp-demo/rust_dsp/Cargo.toml \
	tests/mcdc/Cargo.toml

fmt: ## Format all workspace and standalone Rust crates with rustfmt
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --all
	@set -e; for m in $(STANDALONE_CARGO_MANIFESTS); do \
		PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --manifest-path "$$m"; \
	done
	PATH="$(HOME)/.cargo/bin:$(PATH)" rustfmt --edition 2024 crates/rustauto-profiler-builtins/src/lib.rs

FMT_CHECK_STANDALONE_TARGETS := $(addprefix fmt-check-manifest-,$(STANDALONE_CARGO_MANIFESTS))
LINT_SUBTARGETS := \
	fmt-check \
	lint-clippy-workspace \
	lint-clippy-atomic64 \
	lint-ruff \
	lint-shellcheck \
	lint-hygiene

.PHONY: fmt-check-workspace fmt-check-profiler-builtins $(FMT_CHECK_STANDALONE_TARGETS) $(LINT_SUBTARGETS)

fmt-check-workspace:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --all -- --check

$(FMT_CHECK_STANDALONE_TARGETS): fmt-check-manifest-%:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) fmt --manifest-path $* -- --check

fmt-check-profiler-builtins:
	PATH="$(HOME)/.cargo/bin:$(PATH)" rustfmt --edition 2024 --check crates/rustauto-profiler-builtins/src/lib.rs

fmt-check: fmt-check-workspace $(FMT_CHECK_STANDALONE_TARGETS) fmt-check-profiler-builtins ## Check Rust formatting across workspace and standalone crates

lint-clippy-workspace:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) clippy --workspace --all-targets -- -D warnings

lint-clippy-atomic64:
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) clippy --manifest-path crates/rustauto-atomic64/Cargo.toml --all-targets -- -D warnings

lint-ruff:
	$(RUFF) check --select E4,E7,E9,F scripts/ tests/ bsp/

lint-shellcheck:
	$(SHELLCHECK) scripts/*.sh

lint-hygiene:
	python3 scripts/check-hygiene.py

lint: $(LINT_SUBTARGETS) ## Run rustfmt, clippy, ruff, shellcheck, and file hygiene checks

check-env: ## Verify host toolchain, LLVM headers, and disk space
	bash scripts/check-env.sh

check-docs: ## Verify documentation consistency checks
	python3 scripts/check-docs.py
	python3 scripts/verify-traceability.py
	python3 scripts/check-upstream-errata.py

check-examples: ## Verify Cargo example portability (no parent-relative paths)
	@set -e; \
	for f in \
		examples/cargo-multicore-demo/.cargo/config.toml \
		examples/cargo-multicore-demo/Cargo.toml \
		examples/cargo-nostd-demo/.cargo/config.toml \
		examples/cargo-nostd-demo/Cargo.toml \
		examples/cargo-c-ffi-demo/.cargo/config.toml \
		examples/cargo-std-demo/.cargo/config.toml \
		examples/cargo-std-demo/Cargo.toml \
		examples/cmake-cpp-demo/rust_dsp/Cargo.toml; do \
		if grep -q '\.\./\.\./' "$$f"; then echo "ERROR: parent-relative path found in $$f" >&2; exit 1; fi; \
	done; \
	if grep -vF 'rustauto-cc = { path = "../../crates/rustauto-cc" }' examples/cargo-c-ffi-demo/Cargo.toml | grep -q '\.\./\.\./'; then \
		echo "ERROR: unexpected parent-relative path found in examples/cargo-c-ffi-demo/Cargo.toml" >&2; exit 1; \
	fi; \
	if grep -qE '(-Tdefault\.ld|dead-reloc-in-nonalloc)' examples/cargo-std-demo/.cargo/config.toml; then \
		echo "ERROR: manual LLD defaults should not be repeated in examples/cargo-std-demo/.cargo/config.toml" >&2; exit 1; \
	fi
	@echo "Cargo example portability checks passed."

generate-targets: ## Regenerate targets/*.json from canonical catalog
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run --quiet -p rustauto-targets --bin rustauto-targets -- generate

check-targets: ## Check target catalog parity (JSON, rustc patch, Safety Manual)
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run --quiet -p rustauto-targets --bin rustauto-targets -- check

check-specs: ## Verify target specs match rustc patch via rustauto-safety-check
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) run -p rustauto-targets --bin rustauto-safety-check -- --check-specs

update-patches: ## Regenerate patches/*.patch from upstream/ HEAD
	git -C upstream/llvm-project diff HEAD > patches/llvm-22-rustauto.patch
	git -C upstream/rust diff HEAD > patches/rust-1.101-rustauto.patch
	@echo "Updated patches/llvm-22-rustauto.patch and patches/rust-1.101-rustauto.patch from HEAD."

check-patches: ## Verify upstream LLVM/Rust patch integrity and sync
	@set -e; \
	for p in patches/llvm-22-rustauto.patch patches/rust-1.101-rustauto.patch; do \
		test -s "$$p" || (echo "ERROR: empty or missing $$p" >&2; exit 1); \
		git apply --stat "$$p" >/dev/null; \
	done; \
	for spec in upstream/llvm-project:patches/llvm-22-rustauto.patch upstream/rust:patches/rust-1.101-rustauto.patch; do \
		repo="$${spec%%:*}"; patch="$${spec#*:}"; \
		if [ -d "$$repo/.git" ]; then \
			tmp=$$(mktemp); trap 'rm -f "$$tmp"' EXIT; \
			git -C "$$repo" diff HEAD > "$$tmp"; \
			diff -u "$$tmp" "$$patch" || (echo "ERROR: $$patch is out of sync with $$repo (run make update-patches)" >&2; exit 1); \
			git -C "$$repo" apply --reverse --check "$(CURDIR)/$$patch"; \
			rm -f "$$tmp"; trap - EXIT; \
		fi; \
	done
	@echo "Patch integrity and upstream sync checks passed."

C_RUNTIME_HOST_HDRS := $(shell find runtime/c/include runtime/c/src -maxdepth 3 -type f \( -name '*.h' -o -name '*.hpp' -o -not -name '*.*' \) 2>/dev/null)

C_RUNTIME_HOST_CFLAGS := -O2 -ffreestanding -fno-builtin -nostdlibinc -I runtime/c/include -I runtime/c/src -Wall -Werror
C_RUNTIME_HOST_CXX_TEST_FLAGS := -std=c++17 -O2 -nostdinc++ -nostdlibinc -I runtime/c/include/c++/v1 -I runtime/c/include -Wall -Werror

C_RUNTIME_HOST_STDLIB_DEFS := \
	-Dmalloc=ra_malloc -Dcalloc=ra_calloc -Drealloc=ra_realloc -Daligned_alloc=ra_aligned_alloc -Dmemalign=ra_memalign -Dfree=ra_free \
	-Dmallinfo=ra_mallinfo -Dmallinfo2=ra_mallinfo2 -Dmalloc_stats=ra_malloc_stats \
	-Dqsort=ra_qsort -Dbsearch=ra_bsearch -Dstrtol=ra_strtol -Dstrtoul=ra_strtoul \
	-Dstrtoll=ra_strtoll -Dstrtoull=ra_strtoull -Dstrtoimax=ra_strtoimax -Dstrtoumax=ra_strtoumax \
	-Dstrtod=ra_strtod -Dstrtof=ra_strtof \
	-Drand=ra_rand -Dsrand=ra_srand -Datoll=ra_atoll -Datof=ra_atof \
	-Datoi=ra_atoi -Datol=ra_atol -Dabs=ra_abs -Dlabs=ra_labs -Dllabs=ra_llabs -Dimaxabs=ra_imaxabs \
	-Ddiv=ra_div -Dldiv=ra_ldiv -Dlldiv=ra_lldiv -Dimaxdiv=ra_imaxdiv

C_RUNTIME_HOST_STDIO_DEFS := \
	-Dvsnprintf=ra_vsnprintf -Dsnprintf=ra_snprintf -Dvsprintf=ra_vsprintf -Dsprintf=ra_sprintf \
	-Dvprintf=ra_vprintf -Dprintf=ra_printf -Dvfprintf=ra_vfprintf -Dfprintf=ra_fprintf \
	-Dputchar=ra_putchar -Dputs=ra_puts -Dfputc=ra_fputc -Dfputs=ra_fputs \
	-Dfwrite=ra_fwrite -Dfread=ra_fread -Dfflush=ra_fflush \
	-Dgetchar=ra_getchar -Dfgets=ra_fgets -Dstdin=ra_stdin -Dstdout=ra_stdout -Dstderr=ra_stderr \
	-Dvsscanf=ra_vsscanf -Dsscanf=ra_sscanf

C_RUNTIME_HOST_TIME_DEFS := \
	-Dclock=ra_clock -Dtime=ra_time -Ddifftime=ra_difftime -Dtimespec_get=ra_timespec_get \
	-Dmktime=ra_mktime -Dgmtime=ra_gmtime -Dgmtime_r=ra_gmtime_r \
	-Dlocaltime=ra_localtime -Dlocaltime_r=ra_localtime_r -Dstrftime=ra_strftime

C_RUNTIME_HOST_STRING_DEFS := \
	-Dmemcpy=ra_memcpy -Dmemmove=ra_memmove -Dmemset=ra_memset -Dmemcmp=ra_memcmp -Dmemchr=ra_memchr \
	-Dstrlen=ra_strlen -Dstrnlen=ra_strnlen -Dstrcmp=ra_strcmp -Dstrncmp=ra_strncmp \
	-Dstrcpy=ra_strcpy -Dstrncpy=ra_strncpy -Dstrcat=ra_strcat -Dstrncat=ra_strncat \
	-Dstrchr=ra_strchr -Dstrrchr=ra_strrchr -Dstrstr=ra_strstr \
	-Dstrspn=ra_strspn -Dstrcspn=ra_strcspn -Dstrpbrk=ra_strpbrk \
	-Dstrtok_r=ra_strtok_r -Dstrerror=ra_strerror

C_RUNTIME_HOST_FENV_DEFS := \
	-Dfeclearexcept=ra_feclearexcept -Dfegetexceptflag=ra_fegetexceptflag \
	-Dferaiseexcept=ra_feraiseexcept -Dfesetexceptflag=ra_fesetexceptflag \
	-Dfetestexcept=ra_fetestexcept -Dfegetround=ra_fegetround -Dfesetround=ra_fesetround \
	-Dfegetenv=ra_fegetenv -Dfeholdexcept=ra_feholdexcept -Dfesetenv=ra_fesetenv \
	-Dfeupdateenv=ra_feupdateenv

C_RUNTIME_HOST_WCHAR_DEFS := \
	-Dwcslen=ra_wcslen -Dwcscpy=ra_wcscpy -Dwcsncpy=ra_wcsncpy -Dwcscmp=ra_wcscmp \
	-Dwcsncmp=ra_wcsncmp -Dwcschr=ra_wcschr -Dwcsrchr=ra_wcsrchr \
	-Dwmemcpy=ra_wmemcpy -Dwmemmove=ra_wmemmove -Dwmemset=ra_wmemset \
	-Dwmemcmp=ra_wmemcmp -Dwmemchr=ra_wmemchr

build/c-runtime-host/decimal_float.o: runtime/c/src/decimal_float.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -ffreestanding -fno-builtin -ffunction-sections -fdata-sections -nostdlibinc \
		-I runtime/c/include -I runtime/c/src -Wall -Werror \
		-c runtime/c/src/decimal_float.c -o $@

build/c-runtime-host/twoway.o: runtime/c/src/twoway.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -ffreestanding -fno-builtin -ffunction-sections -fdata-sections -nostdlibinc \
		-I runtime/c/include -I runtime/c/src -Wall -Werror \
		-c runtime/c/src/twoway.c -o $@

build/c-runtime-host/stdlib.o: runtime/c/src/stdlib.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_STDLIB_DEFS) \
		-c runtime/c/src/stdlib.c -o $@

build/c-runtime-host/stdio.o: runtime/c/src/stdio.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_STDIO_DEFS) \
		-c runtime/c/src/stdio.c -o $@

build/c-runtime-host/crt_start.o: runtime/c/src/crt_start.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) \
		-Dabort=ra_abort -Dexit=ra_exit -D_Exit=ra__Exit -Datexit=ra_atexit \
		-D__assert_fail=ra_assert_fail -D__errno_location=ra_errno_location \
		-D__rustauto_crt_start=ra_crt_start \
		-c runtime/c/src/crt_start.c -o $@

build/c-runtime-host/stdlib_irqhook.o: runtime/c/src/stdlib.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) -DRUSTAUTO_LOCK_TEST_HOOKS $(C_RUNTIME_HOST_STDLIB_DEFS) \
		-c runtime/c/src/stdlib.c -o $@

build/c-runtime-host/stdio_irqhook.o: runtime/c/src/stdio.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) -DRUSTAUTO_LOCK_TEST_HOOKS $(C_RUNTIME_HOST_STDIO_DEFS) \
		-c runtime/c/src/stdio.c -o $@

build/c-runtime-host/cxxabi_irqhook.o: runtime/c/src/cxxabi.cpp $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -ffreestanding -fno-builtin -fno-exceptions -frtti -nostdlibinc \
		-I runtime/c/include/c++/v1 -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-DRUSTAUTO_LOCK_TEST_HOOKS \
		-Dmalloc=ra_malloc -Daligned_alloc=ra_aligned_alloc -Dfree=ra_free \
		-D__cxa_guard_acquire=ra_cxa_guard_acquire -D__cxa_guard_release=ra_cxa_guard_release \
		-D__cxa_guard_abort=ra_cxa_guard_abort \
		-D__cxa_atexit=ra_cxa_atexit -D__cxa_finalize=ra_cxa_finalize \
		-c runtime/c/src/cxxabi.cpp -o $@

build/c-runtime-host/cxxabi.o: runtime/c/src/cxxabi.cpp $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -ffreestanding -fno-builtin -fno-exceptions -frtti -nostdlibinc \
		-I runtime/c/include/c++/v1 -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-D__cxa_atexit=ra_cxa_atexit -D__cxa_finalize=ra_cxa_finalize \
		-c runtime/c/src/cxxabi.cpp -o $@

build/c-runtime-host/math.o: runtime/c/src/math.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) \
		-Dfmod=ra_fmod -Dfmodf=ra_fmodf -Dtrunc=ra_trunc -Dtruncf=ra_truncf \
		-Dfabs=ra_fabs -Dfabsf=ra_fabsf -Dcopysign=ra_copysign -Dcopysignf=ra_copysignf \
		-Dldexp=ra_ldexp -Dldexpf=ra_ldexpf -Dfrexp=ra_frexp -Dfrexpf=ra_frexpf \
		-Dfloor=ra_floor -Dfloorf=ra_floorf -Dceil=ra_ceil -Dceilf=ra_ceilf \
		-Dround=ra_round -Droundf=ra_roundf -Dfmin=ra_fmin -Dfminf=ra_fminf \
		-Dfmax=ra_fmax -Dfmaxf=ra_fmaxf -Dfma=ra_fma -Dfmaf=ra_fmaf \
		-Dsqrt=ra_sqrt -Dsqrtf=ra_sqrtf -Dexp=ra_exp -Dexpf=ra_expf \
		-Dexp2=ra_exp2 -Dexp2f=ra_exp2f -Dlog=ra_log -Dlogf=ra_logf \
		-Dlog2=ra_log2 -Dlog2f=ra_log2f -Dlog10=ra_log10 -Dlog10f=ra_log10f \
		-Dpow=ra_pow -Dpowf=ra_powf -Dhypot=ra_hypot -Dhypotf=ra_hypotf \
		-Dmodf=ra_modf -Dmodff=ra_modff -Dsin=ra_sin -Dsinf=ra_sinf \
		-Dcos=ra_cos -Dcosf=ra_cosf -Dtan=ra_tan -Dtanf=ra_tanf \
		-Dasin=ra_asin -Dasinf=ra_asinf -Dacos=ra_acos -Dacosf=ra_acosf \
		-Datan=ra_atan -Datanf=ra_atanf -Datan2=ra_atan2 -Datan2f=ra_atan2f \
		-Dsinh=ra_sinh -Dsinhf=ra_sinhf -Dcosh=ra_cosh -Dcoshf=ra_coshf \
		-Dtanh=ra_tanh -Dtanhf=ra_tanhf \
		-Dcbrt=ra_cbrt -Dcbrtf=ra_cbrtf -Dexpm1=ra_expm1 -Dexpm1f=ra_expm1f \
		-Dlog1p=ra_log1p -Dlog1pf=ra_log1pf -Dasinh=ra_asinh -Dasinhf=ra_asinhf \
		-Dacosh=ra_acosh -Dacoshf=ra_acoshf -Datanh=ra_atanh -Datanhf=ra_atanhf \
		-Drint=ra_rint -Drintf=ra_rintf -Dlrint=ra_lrint -Dlrintf=ra_lrintf \
		-Dlround=ra_lround -Dlroundf=ra_lroundf -Dremainder=ra_remainder -Dremainderf=ra_remainderf \
		-Dscalbn=ra_scalbn -Dscalbnf=ra_scalbnf -Dnextafter=ra_nextafter -Dnextafterf=ra_nextafterf \
		-Derf=ra_erf -Derff=ra_erff -Derfc=ra_erfc -Derfcf=ra_erfcf \
		-Dfegetround=ra_fegetround \
		-c runtime/c/src/math.c -o $@

build/c-runtime-host/time.o: runtime/c/src/time.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_TIME_DEFS) \
		-c runtime/c/src/time.c -o $@

build/c-runtime-host/string.o: runtime/c/src/string.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -ffreestanding -fno-builtin -nostdlibinc -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-Dmemcpy=ra_memcpy -Dmemmove=ra_memmove -Dmemset=ra_memset -Dmemcmp=ra_memcmp -Dmemchr=ra_memchr \
		-Dstrlen=ra_strlen -Dstrnlen=ra_strnlen -Dstrcmp=ra_strcmp -Dstrncmp=ra_strncmp \
		-Dstrcpy=ra_strcpy -Dstrncpy=ra_strncpy -Dstrcat=ra_strcat -Dstrncat=ra_strncat \
		-Dstrchr=ra_strchr -Dstrrchr=ra_strrchr -Dstrstr=ra_strstr \
		-Dstrspn=ra_strspn -Dstrcspn=ra_strcspn -Dstrpbrk=ra_strpbrk \
		-Dstrtok_r=ra_strtok_r -Dstrerror=ra_strerror \
		-c runtime/c/src/string.c -o $@

build/c-runtime-host/fenv.o: runtime/c/src/fenv.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_FENV_DEFS) \
		-c runtime/c/src/fenv.c -o $@

build/c-runtime-host/wchar.o: runtime/c/src/wchar.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_WCHAR_DEFS) \
		-c runtime/c/src/wchar.c -o $@

build/c-runtime-host/mutex.o: runtime/c/src/mutex.cpp $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -ffreestanding -fno-builtin -fno-exceptions -frtti -nostdlibinc \
		-I runtime/c/include/c++/v1 -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-c runtime/c/src/mutex.cpp -o $@

build/c-runtime-host/stdlib_alloc_overflow_test: build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdlib_alloc_overflow_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdlib_alloc_overflow_test.c build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o -o $@

build/c-runtime-host/stdlib_realloc_concurrency_test: build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdlib_realloc_concurrency_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror -pthread tests/runtime/stdlib_realloc_concurrency_test.c build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o -o $@

build/c-runtime-host/stdio_rtt_test: build/c-runtime-host/stdio_irqhook.o build/c-runtime-host/decimal_float.o build/c-runtime-host/crt_start.o $(wildcard tests/runtime/stdio_rtt_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror -pthread tests/runtime/stdio_rtt_test.c build/c-runtime-host/stdio_irqhook.o build/c-runtime-host/decimal_float.o build/c-runtime-host/crt_start.o -lm -o $@

build/c-runtime-host/stdio_rtt_override_test: build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdio_rtt_override_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdio_rtt_override_test.c build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/stdio_rtt_write_override_test: build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdio_rtt_write_override_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdio_rtt_write_override_test.c build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/lock_irqsave_test.o: $(wildcard tests/runtime/lock_irqsave_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -fno-exceptions -fno-rtti -I runtime/c/src -Wall -Werror \
		-c tests/runtime/lock_irqsave_test.cpp -o $@

build/c-runtime-host/lock_irqsave_test: build/c-runtime-host/lock_irqsave_test.o build/c-runtime-host/stdlib_irqhook.o build/c-runtime-host/stdio_irqhook.o build/c-runtime-host/decimal_float.o build/c-runtime-host/cxxabi_irqhook.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror -pthread \
		build/c-runtime-host/lock_irqsave_test.o \
		build/c-runtime-host/stdlib_irqhook.o \
		build/c-runtime-host/stdio_irqhook.o \
		build/c-runtime-host/decimal_float.o \
		build/c-runtime-host/cxxabi_irqhook.o \
		-lm -o $@

build/c-runtime-host/std_function_copy_test: $(wildcard tests/runtime/std_function_copy_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) $(C_RUNTIME_HOST_CXX_TEST_FLAGS) -fno-exceptions -fno-rtti \
		tests/runtime/std_function_copy_test.cpp -o $@

build/c-runtime-host/std_sort_test: $(wildcard tests/runtime/std_sort_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) $(C_RUNTIME_HOST_CXX_TEST_FLAGS) -fno-exceptions -fno-rtti \
		tests/runtime/std_sort_test.cpp -o $@

build/c-runtime-host/stdlib_qsort_test: build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdlib_qsort_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdlib_qsort_test.c build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o -o $@

build/c-runtime-host/stdlib_strtol_test: build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdlib_strtol_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdlib_strtol_test.c build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o -o $@

build/c-runtime-host/stdio_fmt_edge_test: build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdio_fmt_edge_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdio_fmt_edge_test.c build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/math_fmod_test: build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/math_fmod_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/math_fmod_test.c build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/math_sqrt_powf_test: build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/math_sqrt_powf_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/math_sqrt_powf_test.c build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/math_expanded_test: build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/math_expanded_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/math_expanded_test.c build/c-runtime-host/math.o build/c-runtime-host/fenv.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/stdlib_expanded_test: build/c-runtime-host/stdlib.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(wildcard tests/runtime/stdlib_expanded_test.c) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stdlib_expanded_test.c build/c-runtime-host/stdlib.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/c11_headers_test.o: $(wildcard tests/runtime/c11_headers_test.c) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) \
		$(C_RUNTIME_HOST_TIME_DEFS) \
		$(C_RUNTIME_HOST_STRING_DEFS) \
		$(C_RUNTIME_HOST_FENV_DEFS) \
		$(C_RUNTIME_HOST_WCHAR_DEFS) \
		-c tests/runtime/c11_headers_test.c -o $@

build/c-runtime-host/c11_headers_test: build/c-runtime-host/c11_headers_test.o build/c-runtime-host/time.o build/c-runtime-host/string.o build/c-runtime-host/twoway.o build/c-runtime-host/fenv.o build/c-runtime-host/wchar.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/c11_headers_test.o \
		build/c-runtime-host/time.o build/c-runtime-host/string.o build/c-runtime-host/twoway.o build/c-runtime-host/fenv.o \
		build/c-runtime-host/wchar.o build/c-runtime-host/crt_start.o \
		build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o -lm -o $@

build/c-runtime-host/cpp17_stl_noexc.o: $(wildcard tests/runtime/cpp17_stl_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) $(C_RUNTIME_HOST_CXX_TEST_FLAGS) -fno-exceptions -fno-rtti \
		-c tests/runtime/cpp17_stl_test.cpp -o $@

build/c-runtime-host/cpp17_stl_noexc: build/c-runtime-host/cpp17_stl_noexc.o build/c-runtime-host/mutex.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o build/c-runtime-host/twoway.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/cpp17_stl_noexc.o \
		build/c-runtime-host/mutex.o build/c-runtime-host/crt_start.o \
		build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o build/c-runtime-host/twoway.o -lm -o $@

build/c-runtime-host/cpp17_stl_exc.o: $(wildcard tests/runtime/cpp17_stl_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) $(C_RUNTIME_HOST_CXX_TEST_FLAGS) -fexceptions -frtti \
		-c tests/runtime/cpp17_stl_test.cpp -o $@

build/c-runtime-host/cpp17_stl_exc: build/c-runtime-host/cpp17_stl_exc.o build/c-runtime-host/mutex.o build/c-runtime-host/crt_start.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o build/c-runtime-host/twoway.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -O2 -Wall -Werror build/c-runtime-host/cpp17_stl_exc.o \
		build/c-runtime-host/mutex.o build/c-runtime-host/crt_start.o \
		build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o build/c-runtime-host/twoway.o -lm -o $@

build/c-runtime-host/stack_protector.o: $(wildcard runtime/c/src/stack_protector.c) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) -fno-stack-protector \
		-D__stack_chk_guard=ra_stack_chk_guard -D__stack_chk_fail=ra_stack_chk_fail -Dabort=ra_abort \
		-c runtime/c/src/stack_protector.c -o $@

build/c-runtime-host/stack_protector_test: $(wildcard tests/runtime/stack_protector_test.c) build/c-runtime-host/stack_protector.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stack_protector_test.c build/c-runtime-host/stack_protector.o -o $@

build/c-runtime-host/stack_protector_override_test: $(wildcard tests/runtime/stack_protector_override_test.c) build/c-runtime-host/stack_protector.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror tests/runtime/stack_protector_override_test.c build/c-runtime-host/stack_protector.o -o $@

build/c-runtime-host/atomic64_irqhook.o: runtime/c/src/atomic64.c $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) -DRUSTAUTO_LOCK_TEST_HOOKS \
		-c runtime/c/src/atomic64.c -o $@

build/c-runtime-host/atomic64_test: $(wildcard tests/runtime/atomic64_test.c) build/c-runtime-host/atomic64_irqhook.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror -pthread tests/runtime/atomic64_test.c build/c-runtime-host/atomic64_irqhook.o -o $@

build/c-runtime-host/autosar_headers_test.o: $(wildcard tests/runtime/autosar_headers_test.c) $(wildcard runtime/c/include/autosar/*.h) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -std=c11 -O2 -ffreestanding -nostdlibinc -isystem runtime/c/include/autosar \
		-Wall -Werror -c tests/runtime/autosar_headers_test.c -o $@

build/c-runtime-host/autosar_headers_test: build/c-runtime-host/autosar_headers_test.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/autosar_headers_test.o -o $@

build/c-runtime-host/cxxabi_rtti_test.o: $(wildcard tests/runtime/cxxabi_rtti_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -fno-exceptions -frtti -nostdinc++ -nostdlibinc \
		-I runtime/c/include/c++/v1 -I runtime/c/include -Wall -Werror \
		-c tests/runtime/cxxabi_rtti_test.cpp -o $@

build/c-runtime-host/cxxabi_rtti_test: build/c-runtime-host/cxxabi_rtti_test.o build/c-runtime-host/cxxabi.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/cxxabi_rtti_test.o build/c-runtime-host/cxxabi.o -o $@

build/c-runtime-host/cxxabi_ra_alloc.o: runtime/c/src/cxxabi.cpp $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) -std=c++17 -O2 -ffreestanding -fno-builtin -fno-exceptions -frtti -nostdlibinc \
		-I runtime/c/include/c++/v1 -I runtime/c/include -I runtime/c/src -Wall -Werror \
		-Dmalloc=ra_malloc -Daligned_alloc=ra_aligned_alloc -Dfree=ra_free \
		-D__cxa_atexit=ra_cxa_atexit -D__cxa_finalize=ra_cxa_finalize \
		-c runtime/c/src/cxxabi.cpp -o $@

build/c-runtime-host/stdlib_aligned_telemetry_test.o: $(wildcard tests/runtime/stdlib_aligned_telemetry_test.c) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_STDLIB_DEFS) \
		-c tests/runtime/stdlib_aligned_telemetry_test.c -o $@

build/c-runtime-host/stdlib_aligned_telemetry_test: build/c-runtime-host/stdlib_aligned_telemetry_test.o build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/stdlib_aligned_telemetry_test.o \
		build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o -o $@

build/c-runtime-host/inttypes_test.o: $(wildcard tests/runtime/inttypes_test.c) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) $(C_RUNTIME_HOST_CFLAGS) $(C_RUNTIME_HOST_STDLIB_DEFS) $(C_RUNTIME_HOST_STDIO_DEFS) \
		-c tests/runtime/inttypes_test.c -o $@

build/c-runtime-host/inttypes_test: build/c-runtime-host/inttypes_test.o build/c-runtime-host/stdlib.o build/c-runtime-host/stdio.o build/c-runtime-host/decimal_float.o build/c-runtime-host/crt_start.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/inttypes_test.o \
		build/c-runtime-host/stdlib.o build/c-runtime-host/stdio.o \
		build/c-runtime-host/decimal_float.o build/c-runtime-host/crt_start.o -lm -o $@

build/c-runtime-host/cxx17_aligned_new_test.o: $(wildcard tests/runtime/cxx17_aligned_new_test.cpp) $(C_RUNTIME_HOST_HDRS) $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CXX) $(C_RUNTIME_HOST_CXX_TEST_FLAGS) -fno-exceptions -fno-rtti $(C_RUNTIME_HOST_STDLIB_DEFS) \
		-c tests/runtime/cxx17_aligned_new_test.cpp -o $@

build/c-runtime-host/cxx17_aligned_new_test: build/c-runtime-host/cxx17_aligned_new_test.o build/c-runtime-host/cxxabi_ra_alloc.o build/c-runtime-host/stdlib.o build/c-runtime-host/decimal_float.o $(FORCE_PREREQ)
	@mkdir -p $(@D)
	$(HOST_CC) -O2 -Wall -Werror build/c-runtime-host/cxx17_aligned_new_test.o \
		build/c-runtime-host/cxxabi_ra_alloc.o build/c-runtime-host/stdlib.o \
		build/c-runtime-host/decimal_float.o -o $@

C_RUNTIME_HOST_TESTS := \
	stdlib_alloc_overflow_test \
	stdlib_aligned_telemetry_test \
	stdlib_realloc_concurrency_test \
	inttypes_test \
	cxx17_aligned_new_test \
	stdio_rtt_test \
	stdio_rtt_override_test \
	stdio_rtt_write_override_test \
	lock_irqsave_test \
	std_function_copy_test \
	std_sort_test \
	stdlib_qsort_test \
	stdlib_strtol_test \
	stdio_fmt_edge_test \
	math_fmod_test \
	math_sqrt_powf_test \
	math_expanded_test \
	stdlib_expanded_test \
	c11_headers_test \
	cpp17_stl_noexc \
	cpp17_stl_exc \
	autosar_headers_test \
	cxxabi_rtti_test \
	stack_protector_test \
	stack_protector_override_test \
	atomic64_test

C_RUNTIME_HOST_TEST_TARGETS := $(addprefix test-c-runtime-host-,$(C_RUNTIME_HOST_TESTS))
.PHONY: $(C_RUNTIME_HOST_TEST_TARGETS)

$(C_RUNTIME_HOST_TEST_TARGETS): test-c-runtime-host-%: build/c-runtime-host/%
	$<

.PHONY: test-c-runtime-host-autosar-optin
test-c-runtime-host-autosar-optin:
	if $(HOST_CC) -std=c11 -ffreestanding -nostdlibinc -I runtime/c/include -fsyntax-only \
		tests/runtime/autosar_headers_test.c >/dev/null 2>&1; then \
		echo "ERROR: AUTOSAR headers must remain opt-in and excluded from default include/" >&2; exit 1; \
	fi

test-c-runtime-host: $(C_RUNTIME_HOST_TEST_TARGETS) test-c-runtime-host-autosar-optin ## Build and run host C runtime allocator and RTT console tests

PYTHON_HOST_TEST_SUITES := \
	tests/test_elf32_util.py \
	tests/test_hil_common.py \
	tests/test_hil_u2b24e.py \
	tests/validation/test_qemu_trace_tailing.py \
	tests/validation/test_parallel_runners.py \
	tests/test_generate_sbom.py \
	tests/test_release_packaging.py \
	tests/test_ccrh_multilib_config.py \
	tests/test_check_docs.py \
	tests/test_gen_bsp_linker_scripts.py \
	tests/test_gen_bsp_gdbinit.py \
	tests/test_clang_tidy_report.py \
	tests/test_clippy_report.py \
	tests/test_autosar_headers.py \
	tests/test_rlink_to_ld.py \
	tests/test_gdb_helpers_and_svd.py \
	tests/test_qualification_negative.py \
	tests/test_run_qkit.py \
	tests/test_fls_validation.py \
	tests/test_audit_target_libs.py \
	tests/test_traceability.py \
	tests/test_upstream_errata.py \
	tests/test_compiletest.py \
	tests/test_rust_fuzz.py \
	tests/test_core_alloc.py \
	tests/test_abi_torture.py \
	tests/test_rh850_shared_runtime_ram.py \
	tests/test_multicore_linker_layout.py

PYTHON_HOST_TEST_TARGETS := $(addprefix test-python-host-,$(PYTHON_HOST_TEST_SUITES))
.PHONY: $(PYTHON_HOST_TEST_TARGETS)

$(PYTHON_HOST_TEST_TARGETS): test-python-host-%:
	PATH="$(HOME)/.cargo/bin:$(PATH)" python3 -m unittest $*

test-python-host: $(PYTHON_HOST_TEST_TARGETS) ## Run offline Python unittest suites (ELF32, HIL helpers, QEMU trace tailing, parallel runners, SBOM, release packaging, CC-RH multilib, BSP linker scripts)

test: test-c-runtime-host test-python-host ## Run host C runtime, Python unit, Cargo workspace, rustauto-atomic64 host, flash-ELF, CLI contract, and startup parity tests
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test --workspace
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test --manifest-path crates/rustauto-atomic64/Cargo.toml
	python3 scripts/verify-tricore-flash-elf.py --self-test
	python3 tests/test_cli_contracts.py
	python3 tests/test_ci_cache_stamps.py
	python3 scripts/test-startup-parity.py --static-only

qemu-smoke: ## Run rustauto-qemu-runner smoke tests
	PATH="$(HOME)/.cargo/bin:$(PATH)" $(CARGO) test -p rustauto-qemu-runner -- --nocapture

clean-tests: ## Remove only test output folders under build/
	rm -rf build/tblgen build/codegen build/rustc build/rustc-std build/bsp build/c-runtime-host \
		build/clang build/clang-hil build/clang-installed build/clang-lto build/clang-standalone \
		build/cargo-example build/cargo-std-example build/cargo-c-ffi build/cargo-multicore build/cmake-demo \
		build/package-standalone build/stack-analyzer build/validation build/vendor-abi build/qkit build/clause12 build/rust-fuzz build/hil

clean: ## Remove target/ and disposable build/ outputs (preserves LLVM/venv)
	rm -rf target
	if [ -d build ]; then find build -mindepth 1 -maxdepth 1 ! -name 'llvm-rustc' ! -name 'llvm' ! -name 'venv-hil' -exec rm -rf {} +; fi
	@echo "Cleaned target/ and disposable build/ outputs (preserved build/llvm-rustc, build/llvm, build/venv-hil; use 'make distclean' to wipe everything)."

distclean: ## Remove all of build/ and target/ (including LLVM/venv)
	rm -rf build target

include mk/build.mk
include mk/test-rust.mk
include mk/test-c.mk
include mk/hil.mk
include mk/packaging.mk
