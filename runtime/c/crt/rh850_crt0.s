	/* Default C/C++17 startup stub for Renesas RH850/U2x (G3M / G4MH) */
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
	rh850_zero_cluster_ram_ecc
	rh850_copy_data
	rh850_init_shared_ram

.ifdef RH850_CCRH
	jarl ___rustauto_crt_start, r31
.else
	jarl __rustauto_crt_start, r31
.endif
	.globl _halt
_halt:
	halt
	jr _halt
	.size _start, . - _start
