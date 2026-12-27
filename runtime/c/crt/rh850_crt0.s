	.include "bsp/common/rh850_vectors.inc"
	.include "bsp/common/rh850_startup.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	rh850_init_gprs
	rh850_init_sysregs

	/* Zero-initialize Local RAM for ECC consistency (covers .bss, .heap, and .stack). */
	rh850_zero_words __LRAM_BEGIN, __LRAM_END

	/* Set stack pointer and Small Data Area global pointer after Local RAM ECC init. */
	mov __STACK_BEGIN, r3
	mov __gp, r4

	/* Copy initialized .data/.sdata words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	rh850_copy_words __DATA_LMA, __DATA_BEGIN, __DATA_END

	jarl __rustauto_crt_start, r31
	.globl _halt
_halt:
	halt
	jr _halt
	.size _start, . - _start
