	/* RAM-only HIL startup stub for Infineon AURIX TC4D9XP (Core 0, TC1.8) */
	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	disable

	/* Initialize stack pointer (A10) and Small Data Area bases (A0/A1/A8/A9). */
	movh d1, hi:__STACK_BEGIN
	addi d1, d1, lo:__STACK_BEGIN
	mov.a a10, d1
	movh d1, hi:_SMALL_DATA_
	addi d1, d1, lo:_SMALL_DATA_
	mov.a a0, d1
	movh d1, hi:_SMALL_DATA2_
	addi d1, d1, lo:_SMALL_DATA2_
	mov.a a1, d1
	movh d1, hi:_SMALL_DATA3_
	addi d1, d1, lo:_SMALL_DATA3_
	mov.a a8, d1
	movh d1, hi:_SMALL_DATA4_
	addi d1, d1, lo:_SMALL_DATA4_
	mov.a a9, d1

	/* Initialize CSA free list from __CSA_BEGIN..__CSA_END (64-byte frames). */
	movh d1, hi:__CSA_BEGIN
	addi d1, d1, lo:__CSA_BEGIN
	movh d2, hi:__CSA_END
	addi d2, d2, lo:__CSA_END
	mov d0, 0
	mov d8, 16
	/* Encode FCX/PCXI pointer: {addr[31:28] << 16 | addr[21:6]}. */
	extr.u d3, d1, 28, 4
	sh d4, d3, d8
	extr.u d5, d1, 6, 16
	or d6, d4, d5
	mtcr 0xFE00, d0        /* PCXI = 0 */
	mtcr 0xFE38, d6        /* FCX = first CSA frame */
.Lcsa_loop:
	addi d7, d1, 64
	jge.u d7, d2, .Lcsa_last
	extr.u d3, d7, 28, 4
	sh d4, d3, d8
	extr.u d5, d7, 6, 16
	or d6, d4, d5
	mov.a a2, d1
	st.w [a2]0, d6
	mov d1, d7
	j .Lcsa_loop
.Lcsa_last:
	mov.a a2, d1
	st.w [a2]0, d0
	addi d1, d1, -64
	extr.u d3, d1, 28, 4
	sh d4, d3, d8
	extr.u d5, d1, 6, 16
	or d6, d4, d5
	mtcr 0xFE3C, d6        /* LCX = penultimate CSA frame */
	isync

	/* Zero-initialize .sbss and .bss words. */
	movh d5, hi:__SBSS_BEGIN
	addi d5, d5, lo:__SBSS_BEGIN
	movh d6, hi:__SBSS_END
	addi d6, d6, lo:__SBSS_END
	mov d0, 0
.Lsbss_loop:
	jge.u d5, d6, .Lsbss_done
	mov.a a2, d5
	st.w [a2]0, d0
	addi d5, d5, 4
	j .Lsbss_loop
.Lsbss_done:
	movh d5, hi:__BSS_BEGIN
	addi d5, d5, lo:__BSS_BEGIN
	movh d6, hi:__BSS_END
	addi d6, d6, lo:__BSS_END
.Lbss_loop:
	jge.u d5, d6, .Lbss_done
	mov.a a2, d5
	st.w [a2]0, d0
	addi d5, d5, 4
	j .Lbss_loop
.Lbss_done:

	call rust_main
	.globl _halt
_halt:
	debug
	j _halt
