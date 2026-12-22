	.section .text.near,"ax",@progbits
	.globl _start
	.p2align 2
_start:
	jarl far_target, r31
	halt
	jr _start

	.section .text.far,"ax",@progbits
	.globl far_target
	.p2align 2
far_target:
	mov 7, r10
	jmp [r31]
