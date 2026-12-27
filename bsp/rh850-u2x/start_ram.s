	.include "bsp/common/rh850_vectors.inc"
	.include "bsp/common/rh850_startup.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	rh850_init_gprs
	/* Enable FPU (PSW.CU0 = bit 16) and FXU (PSW.CU1 = bit 17); omit bank-2 SR init. */
	rh850_init_sysregs 0x00030000, 0

	/* Zero-initialize .bss and .sbss only (preserve .hil_mailbox and .data). */
	rh850_zero_words __BSS_BEGIN, __BSS_END

	/* Set stack pointer (r3) and Small Data Area global pointer (r4/gp). */
	mov __STACK_BEGIN, r3
	mov __gp, r4

	jarl rust_main, r31
	.globl _halt
_halt:
	halt
	jr _halt
	.size _start, . - _start
