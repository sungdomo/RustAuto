	.section .text.near,"ax",@progbits
	.globl _start
	.p2align 2
_start:
	call far_target
	debug
	j _start

	.section .text.far,"ax",@progbits
	.globl far_target
	.p2align 2
far_target:
	mov d2, 7
	ret
