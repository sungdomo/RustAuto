	/* Default C/C++17 startup stub for Infineon TriCore (TC1.6.2 / TC1.8) */
	.include "bsp/common/tricore_startup.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	tricore_init_core_regs
	tricore_init_csa
	tricore_run_copy_table
	tricore_run_clear_table

	call __rustauto_crt_start
	.globl _halt
_halt:
	j _halt

	/* Weak 44-byte diagnostic record matching rustauto_tricore::TrapInfo. */
	.section .bss._rustauto_last_trap,"aw",@nobits
	.weak _rustauto_last_trap
	.p2align 2
_rustauto_last_trap:
	.space 44
