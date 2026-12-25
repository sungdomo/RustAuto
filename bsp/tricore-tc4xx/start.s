	/* Minimal startup stub for Infineon AURIX TC4Dx (Core 0, TriCore TC1.8) */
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

	/* Walk linker-generated __copy_table: {src, dst, len}, terminated by -1. */
	movh d3, hi:__copy_table
	addi d3, d3, lo:__copy_table
	mov d8, -1
.Lcopy_entry:
	mov.a a3, d3
	ld.w d4, [a3]0          /* src (LMA) */
	jeq d4, d8, .Lcopy_done
	ld.w d5, [a3]4          /* dst (VMA) */
	ld.w d6, [a3]8          /* len (bytes, 4-byte aligned) */
	add d6, d5, d6          /* dst_end = dst + len */
.Lcopy_word:
	jge.u d5, d6, .Lcopy_next
	mov.a a2, d4
	ld.w d0, [a2]0
	mov.a a2, d5
	st.w [a2]0, d0
	addi d4, d4, 4
	addi d5, d5, 4
	j .Lcopy_word
.Lcopy_next:
	addi d3, d3, 12
	j .Lcopy_entry
.Lcopy_done:

	/* Walk linker-generated __clear_table: {dst, len}, terminated by -1. */
	movh d3, hi:__clear_table
	addi d3, d3, lo:__clear_table
	mov d0, 0
.Lclear_entry:
	mov.a a3, d3
	ld.w d5, [a3]0          /* dst (VMA) */
	jeq d5, d8, .Lclear_done
	ld.w d6, [a3]4          /* len (bytes, 4-byte aligned) */
	add d6, d5, d6          /* dst_end = dst + len */
.Lclear_word:
	jge.u d5, d6, .Lclear_next
	mov.a a2, d5
	st.w [a2]0, d0
	addi d5, d5, 4
	j .Lclear_word
.Lclear_next:
	addi d3, d3, 8
	j .Lclear_entry
.Lclear_done:
	isync

	call rust_main
	.globl _halt
_halt:
	j _halt
