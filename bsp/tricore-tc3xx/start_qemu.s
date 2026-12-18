	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	movh d1, hi:__STACK_BEGIN
	addi d1, d1, lo:__STACK_BEGIN
	mov.a a10, d1

	/* Link 32 64-byte CSA frames at 0xD000_1000..0xD000_17C0 (segment 0xD, offset 0x40..0x5F). */
	movh d1, 0xD000
	addi d1, d1, 0x1000
	movh d2, 0x000D
	addi d2, d2, 0x0041
	movh d3, 0x000D
	addi d3, d3, 0x0060
.Lcsa_loop:
	mov.a a2, d1
	st.w [a2]0, d2
	addi d1, d1, 64
	addi d2, d2, 1
	jne d2, d3, .Lcsa_loop

	mov d0, 0
	mov.a a2, d1
	st.w [a2]0, d0

	/* Program PCXI (0xFE00), FCX (0xFE38), LCX (0xFE3C) and synchronize. */
	mtcr 0xFE00, d0
	movh d0, 0x000D
	addi d0, d0, 0x0040
	mtcr 0xFE38, d0
	movh d0, 0x000D
	addi d0, d0, 0x005E
	mtcr 0xFE3C, d0
	isync

	call rust_main
	.globl _halt
_halt:
	j _halt
