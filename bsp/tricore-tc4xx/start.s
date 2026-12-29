	/* Multi-core Flash startup for Infineon AURIX TC4Dx (CPU0..CPU5, TriCore TC1.8) */
	.set TRICORE_TC18, 1
	.include "bsp/common/tricore_startup.inc"
	.include "bsp/common/tricore_traptab.inc"
	.include "bsp/common/tricore_inttab.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	disable

	/* Read CORE_ID CSFR (0xFE1C), low 3 bits identify CPU0..CPU5. */
	mfcr d15, 0xFE1C
	extr.u d15, d15, 0, 3
	jeq d15, 0, .Lcore0
	jeq d15, 1, .Lcore1
	jeq d15, 2, .Lcore2
	jeq d15, 3, .Lcore3
	jeq d15, 4, .Lcore4
	jeq d15, 5, .Lcore5
	j _halt

.Lcore0:
	tricore_init_core_regs
	tricore_init_csa
	tricore_set_isp __ISTACK0
	tricore_init_vectors_tc4xx __TRAPTAB_CPU0, __INTTAB_CPU0, __HVTAB_CPU0

	/* Opt-in watchdog policy hook (weak no-op by default for safety compliance). */
	call _rustauto_watchdog_init

	/* Opt-in early SRAM ECC, MBIST, and cache bring-up hooks (weak no-ops by default). */
	tricore_early_safety_bringup

	/* Opt-in clock/PLL initialization hook (weak no-op by default). */
	call _rustauto_clock_init

	tricore_run_copy_table
	tricore_run_clear_table
	tricore_run_init_array

	/* Opt-in secondary-core release hook (weak no-op by default). */
	call _rustauto_release_secondary_cores

	call rust_main
	j _halt

.Lcore1:
	movh d1, hi:__USTACK1
	addi d1, d1, lo:__USTACK1
	mov.a a10, d1
	tricore_init_sda_bases
	movh d1, hi:__CSA1_BEGIN
	addi d1, d1, lo:__CSA1_BEGIN
	movh d2, hi:__CSA1_END
	addi d2, d2, lo:__CSA1_END
	tricore_init_csa_from_regs
	tricore_set_isp __ISTACK1
	tricore_init_vectors_tc4xx __TRAPTAB_CPU1, __INTTAB_CPU1, __HVTAB_CPU1
	mov d4, 1
	call _rustauto_secondary_watchdog_init
	call rust_main_core1
	j _halt

.Lcore2:
	movh d1, hi:__USTACK2
	addi d1, d1, lo:__USTACK2
	mov.a a10, d1
	tricore_init_sda_bases
	movh d1, hi:__CSA2_BEGIN
	addi d1, d1, lo:__CSA2_BEGIN
	movh d2, hi:__CSA2_END
	addi d2, d2, lo:__CSA2_END
	tricore_init_csa_from_regs
	tricore_set_isp __ISTACK2
	tricore_init_vectors_tc4xx __TRAPTAB_CPU2, __INTTAB_CPU2, __HVTAB_CPU2
	mov d4, 2
	call _rustauto_secondary_watchdog_init
	call rust_main_core2
	j _halt

.Lcore3:
	movh d1, hi:__USTACK3
	addi d1, d1, lo:__USTACK3
	mov.a a10, d1
	tricore_init_sda_bases
	movh d1, hi:__CSA3_BEGIN
	addi d1, d1, lo:__CSA3_BEGIN
	movh d2, hi:__CSA3_END
	addi d2, d2, lo:__CSA3_END
	tricore_init_csa_from_regs
	tricore_set_isp __ISTACK3
	tricore_init_vectors_tc4xx __TRAPTAB_CPU3, __INTTAB_CPU3, __HVTAB_CPU3
	mov d4, 3
	call _rustauto_secondary_watchdog_init
	call rust_main_core3
	j _halt

.Lcore4:
	movh d1, hi:__USTACK4
	addi d1, d1, lo:__USTACK4
	mov.a a10, d1
	tricore_init_sda_bases
	movh d1, hi:__CSA4_BEGIN
	addi d1, d1, lo:__CSA4_BEGIN
	movh d2, hi:__CSA4_END
	addi d2, d2, lo:__CSA4_END
	tricore_init_csa_from_regs
	tricore_set_isp __ISTACK4
	tricore_init_vectors_tc4xx __TRAPTAB_CPU4, __INTTAB_CPU4, __HVTAB_CPU4
	mov d4, 4
	call _rustauto_secondary_watchdog_init
	call rust_main_core4
	j _halt

.Lcore5:
	movh d1, hi:__USTACK5
	addi d1, d1, lo:__USTACK5
	mov.a a10, d1
	tricore_init_sda_bases
	movh d1, hi:__CSA5_BEGIN
	addi d1, d1, lo:__CSA5_BEGIN
	movh d2, hi:__CSA5_END
	addi d2, d2, lo:__CSA5_END
	tricore_init_csa_from_regs
	tricore_set_isp __ISTACK5
	tricore_init_vectors_tc4xx __TRAPTAB_CPU5, __INTTAB_CPU5, __HVTAB_CPU5
	mov d4, 5
	call _rustauto_secondary_watchdog_init
	call rust_main_core5

	.globl _halt
_halt:
	debug
	j _halt
	.size _start, . - _start

	/* Weak opt-in hooks and default secondary-core halt stubs for single-core compatibility. */
	.weak _rustauto_watchdog_init
	.p2align 1
	.type _rustauto_watchdog_init,@function
_rustauto_watchdog_init:
	ret

	.weak _rustauto_secondary_watchdog_init
	.p2align 1
	.type _rustauto_secondary_watchdog_init,@function
_rustauto_secondary_watchdog_init:
	ret

	.weak _rustauto_clock_init
	.p2align 1
	.type _rustauto_clock_init,@function
_rustauto_clock_init:
	ret

	.weak _rustauto_clock_init_failed
	.p2align 1
	.type _rustauto_clock_init_failed,@function
_rustauto_clock_init_failed:
	j _halt

	.weak _rustauto_sram_ecc_init
	.p2align 1
	.type _rustauto_sram_ecc_init,@function
_rustauto_sram_ecc_init:
	ret

	.weak _rustauto_mbist_init
	.p2align 1
	.type _rustauto_mbist_init,@function
_rustauto_mbist_init:
	ret

	.weak _rustauto_cache_init
	.p2align 1
	.type _rustauto_cache_init,@function
_rustauto_cache_init:
	ret

	.weak _rustauto_safety_bringup_failed
	.p2align 1
	.type _rustauto_safety_bringup_failed,@function
_rustauto_safety_bringup_failed:
	j _halt

	.weak _rustauto_release_secondary_cores
	.p2align 1
	.type _rustauto_release_secondary_cores,@function
_rustauto_release_secondary_cores:
	ret

	.weak rust_main_core1
	.weak rust_main_core2
	.weak rust_main_core3
	.weak rust_main_core4
	.weak rust_main_core5
	.p2align 1
rust_main_core1:
rust_main_core2:
rust_main_core3:
rust_main_core4:
rust_main_core5:
	j _halt
