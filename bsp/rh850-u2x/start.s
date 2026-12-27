	/* Multi-PE Flash startup for Renesas RH850/U2x (PE0..PE3, G4MH) */
	.include "bsp/common/rh850_vectors.inc"
	.include "bsp/common/rh850_startup.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	/* Lockstep-safe register initialization BEFORE any PEID branch (U2B HW UM Table 3.259). */
	rh850_init_gprs
	rh850_init_sysregs

	/* Zero-initialize this PE's self-mapped Local RAM (0xFDE00000) for ECC safety. */
	rh850_zero_words __LRAM_BEGIN, __LRAM_END

	/* Initialize stack pointer (r3) and CC-RH cstart.asm base registers (r4=gp, r5=tp, r30=ep). */
	mov __STACK_BEGIN, r3
	mov __gp, r4
	mov __tp, r5
	mov __ep, r30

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
	jarl _rustauto_watchdog_init, r31

	/* Opt-in clock/PLL initialization hook (weak no-op by default). */
	jarl _rustauto_clock_init, r31

	/* Copy initialized .data/.sdata words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	rh850_copy_words __DATA_LMA, __DATA_BEGIN, __DATA_END

	/* Copy shared Cluster RAM initialized data from __SHARED_DATA_LMA. */
	rh850_copy_words __SHARED_DATA_LMA, __SHARED_DATA_BEGIN, __SHARED_DATA_END

	/* Zero shared Cluster RAM .shared_bss. */
	rh850_zero_words __SHARED_BSS_BEGIN, __SHARED_BSS_END

	/* Opt-in secondary-PE release hook (weak no-op by default). */
	jarl _rustauto_release_secondary_cores, r31

.ifdef RH850_CCRH
	jarl _rust_main, r31
.else
	jarl rust_main, r31
.endif
	jr _halt

.Lpe1:
.ifdef RH850_CCRH
	jarl _rust_main_pe1, r31
.else
	jarl rust_main_pe1, r31
.endif
	jr _halt

.Lpe2:
.ifdef RH850_CCRH
	jarl _rust_main_pe2, r31
.else
	jarl rust_main_pe2, r31
.endif
	jr _halt

.Lpe3:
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

	.weak _rustauto_release_secondary_cores
	.p2align 2
	.type _rustauto_release_secondary_cores,@function
_rustauto_release_secondary_cores:
	jmp [r31]

.ifdef RH850_CCRH
	.weak __rustauto_putc
	.p2align 2
	.type __rustauto_putc,@function
__rustauto_putc:
	andi 0xFF, r6, r10
	jmp [r31]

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
