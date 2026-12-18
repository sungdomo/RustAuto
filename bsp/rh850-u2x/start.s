	.section .vectortable,"ax",@progbits
	.globl _reset_vector
	.p2align 1
_reset_vector:
	jr _start

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 1
	.type _start,@function
_start:
	mov __STACK_BEGIN, r3

	/* Copy initialized .data words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	mov __DATA_LMA, r6
	mov __DATA_BEGIN, r7
	mov __DATA_END, r8
.Ldata_loop:
	cmp r8, r7
	bnl .Ldata_done
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Ldata_loop
.Ldata_done:

	/* Zero-initialize .bss words from __BSS_BEGIN..__BSS_END. */
	mov __BSS_BEGIN, r7
	mov __BSS_END, r8
.Lbss_loop:
	cmp r8, r7
	bnl .Lbss_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lbss_loop
.Lbss_done:

	jarl rust_main, r31
	.globl _halt
_halt:
	jr _halt
