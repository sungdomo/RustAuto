	/* Minimal startup stub for Infineon AURIX TC4Dx (Core 0, TriCore TC1.8) */
	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	/* Initialize stack pointer (A10). */
	movh d1, hi:__STACK_BEGIN
	addi d1, d1, lo:__STACK_BEGIN
	mov.a a10, d1

	/* Initialize CSA list from __CSA_BEGIN..__CSA_END (64-byte frames). */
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

	/* Copy initialized .data words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	movh d4, hi:__DATA_LMA
	addi d4, d4, lo:__DATA_LMA
	movh d5, hi:__DATA_BEGIN
	addi d5, d5, lo:__DATA_BEGIN
	movh d6, hi:__DATA_END
	addi d6, d6, lo:__DATA_END
.Ldata_loop:
	jge.u d5, d6, .Ldata_done
	mov.a a2, d4
	ld.w d0, [a2]0
	mov.a a2, d5
	st.w [a2]0, d0
	addi d4, d4, 4
	addi d5, d5, 4
	j .Ldata_loop
.Ldata_done:

	/* Zero-initialize .bss words from __BSS_BEGIN..__BSS_END. */
	movh d5, hi:__BSS_BEGIN
	addi d5, d5, lo:__BSS_BEGIN
	movh d6, hi:__BSS_END
	addi d6, d6, lo:__BSS_END
	mov d0, 0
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
	j _halt
