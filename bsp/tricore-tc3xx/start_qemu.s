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
