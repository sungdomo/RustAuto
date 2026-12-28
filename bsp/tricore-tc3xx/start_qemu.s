	/* QEMU tricore_testboard startup stub for Infineon AURIX TC3xx (TC1.6.2) */
	.include "bsp/common/tricore_startup.inc"
	.include "bsp/common/tricore_traptab.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	tricore_init_core_regs
	tricore_init_csa
	tricore_set_isp __ISTACK0
	tricore_init_vectors_tc3xx
	tricore_run_copy_table
	tricore_run_clear_table
	tricore_run_init_array

	call rust_main
	.globl _halt
_halt:
	j _halt
