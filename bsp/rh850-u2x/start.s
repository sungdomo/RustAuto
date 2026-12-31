	/* Multi-PE Flash startup for Renesas RH850/U2x (PE0..PE3, G4MH) */
	.include "bsp/common/rh850_vectors.inc"
	.include "bsp/common/rh850_startup.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	rh850_init_lockstep_regs
	rh850_zero_local_ram_ecc
	rh850_init_base_regs

	/* Dispatch on PEID (SR0, 2) after lockstep-safe register and Local RAM ECC init. */
	stsr 0, r6, 2		/* PEID */
	andi 7, r6, r6
	cmp 0, r6
	be .Lpe0
	cmp 1, r6
	be .Lpe1
	cmp 2, r6
	be .Lpe2
	cmp 3, r6
	be .Lpe3
	jr _halt

.Lpe0:
	/* Opt-in watchdog policy hook (weak no-op by default for safety compliance). */
.ifdef RH850_CCRH
	jarl __rustauto_watchdog_init, r31
.else
	jarl _rustauto_watchdog_init, r31
.endif

	rh850_zero_cluster_ram_ecc
	rh850_zero_cluster1_ram_ecc

	/* Opt-in clock/PLL initialization hook (weak no-op by default). */
.ifdef RH850_CCRH
	jarl __rustauto_clock_init, r31
.else
	jarl _rustauto_clock_init, r31
.endif

	rh850_copy_data
	rh850_init_shared_ram
	rh850_init_multicore_ram

	/* Opt-in safety bring-up hook (ECM/MPU, weak no-op by default). */
.ifdef RH850_CCRH
	jarl __rustauto_safety_init, r31
.else
	jarl _rustauto_safety_init, r31
.endif

	rh850_run_init_array

	/* Opt-in secondary-PE release hook (weak no-op by default). */
.ifdef RH850_CCRH
	jarl __rustauto_release_secondary_cores, r31
.else
	jarl _rustauto_release_secondary_cores, r31
.endif

.ifdef RH850_CCRH
	jarl _rust_main, r31
.else
	jarl rust_main, r31
.endif
	jr _halt

.Lpe1:
	rh850_copy_data
	rh850_init_pe_ram __DATA_PE1_LMA, __DATA_PE1_BEGIN, __DATA_PE1_END, __BSS_PE1_BEGIN, __BSS_PE1_END
.ifdef RH850_CCRH
	jarl _rust_main_pe1, r31
.else
	jarl rust_main_pe1, r31
.endif
	jr _halt

.Lpe2:
	rh850_copy_data
	rh850_init_pe_ram __DATA_PE2_LMA, __DATA_PE2_BEGIN, __DATA_PE2_END, __BSS_PE2_BEGIN, __BSS_PE2_END
.ifdef RH850_CCRH
	jarl _rust_main_pe2, r31
.else
	jarl rust_main_pe2, r31
.endif
	jr _halt

.Lpe3:
	rh850_copy_data
	rh850_init_pe_ram __DATA_PE3_LMA, __DATA_PE3_BEGIN, __DATA_PE3_END, __BSS_PE3_BEGIN, __BSS_PE3_END
.ifdef RH850_CCRH
	jarl _rust_main_pe3, r31
.else
	jarl rust_main_pe3, r31
.endif

	.globl _halt
.ifdef RH850_CCRH
	.globl __halt
__halt:
.endif
_halt:
	halt
	jr _halt
	.size _start, . - _start

	/* Weak opt-in bring-up hooks and default secondary-PE halt stubs. */
.ifdef RH850_CCRH
	.weak __rustauto_watchdog_init
	.p2align 2
	.type __rustauto_watchdog_init,@function
__rustauto_watchdog_init:
	jmp [r31]

	.weak __rustauto_clock_init
	.p2align 2
	.type __rustauto_clock_init,@function
__rustauto_clock_init:
	jmp [r31]

	.weak __rustauto_clock_init_failed
	.p2align 2
	.type __rustauto_clock_init_failed,@function
__rustauto_clock_init_failed:
	jr _halt

	.weak __rustauto_safety_init
	.p2align 2
	.type __rustauto_safety_init,@function
__rustauto_safety_init:
	jmp [r31]

	.weak __rustauto_safety_init_failed
	.p2align 2
	.type __rustauto_safety_init_failed,@function
__rustauto_safety_init_failed:
	jr _halt

	.weak __rustauto_mpu_board_regions
	.p2align 2
	.type __rustauto_mpu_board_regions,@function
__rustauto_mpu_board_regions:
	mov r0, r10
	jmp [r31]

	.weak __rustauto_release_secondary_cores
	.p2align 2
	.type __rustauto_release_secondary_cores,@function
__rustauto_release_secondary_cores:
	jmp [r31]
.else
	.weak _rustauto_watchdog_init
	.p2align 2
	.type _rustauto_watchdog_init,@function
_rustauto_watchdog_init:
	jmp [r31]

	.weak _rustauto_clock_init
	.p2align 2
	.type _rustauto_clock_init,@function
_rustauto_clock_init:
	jmp [r31]

	.weak _rustauto_clock_init_failed
	.p2align 2
	.type _rustauto_clock_init_failed,@function
_rustauto_clock_init_failed:
	jr _halt

	.weak _rustauto_safety_init
	.p2align 2
	.type _rustauto_safety_init,@function
_rustauto_safety_init:
	jmp [r31]

	.weak _rustauto_safety_init_failed
	.p2align 2
	.type _rustauto_safety_init_failed,@function
_rustauto_safety_init_failed:
	jr _halt

	.weak _rustauto_mpu_board_regions
	.p2align 2
	.type _rustauto_mpu_board_regions,@function
_rustauto_mpu_board_regions:
	mov r0, r10
	jmp [r31]

	.weak _rustauto_release_secondary_cores
	.p2align 2
	.type _rustauto_release_secondary_cores,@function
_rustauto_release_secondary_cores:
	jmp [r31]
.endif

.ifdef RH850_CCRH
	.weak _rust_main_pe1
	.weak _rust_main_pe2
	.weak _rust_main_pe3
	.p2align 2
_rust_main_pe1:
_rust_main_pe2:
_rust_main_pe3:
	jr _halt
.else
	.weak rust_main_pe1
	.weak rust_main_pe2
	.weak rust_main_pe3
	.p2align 2
rust_main_pe1:
rust_main_pe2:
rust_main_pe3:
	jr _halt
.endif
