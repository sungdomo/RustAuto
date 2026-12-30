	.section .text.setjmp,"ax",@progbits
	.globl setjmp
	.p2align 1
	.type setjmp,@function
setjmp:
	/* a4 = jmp_buf env (20 x uint32_t).
	 * On entry, PCXI points to the CSA frame allocated for `call setjmp`.
	 * That CSA holds: [0]=caller_PCXI, [4]=caller_PSW, [8]=caller_A10,
	 * [12]=caller_A11 (caller's return address). Meanwhile `a11` holds
	 * the resume PC right after `call setjmp`. */
	mfcr d0, 0xFE00
	movh d1, 0x000F
	and d2, d0, d1
	mov d3, 12
	sh d2, d2, d3
	movh d1, 0x0001
	addi d1, d1, -1
	and d0, d0, d1
	mov d3, 6
	sh d0, d0, d3
	or d2, d2, d0
	mov.a a2, d2
	ld.w d0, [a2]0
	st.w [a4]0, d0      /* caller PCXI */
	ld.w d0, [a2]4
	st.w [a4]60, d0     /* caller PSW (incl. exact CDC) */
	ld.w d0, [a2]12
	st.w [a4]64, d0     /* caller A11 (outer return addr) */

	st.a [a4]4, a10     /* caller SP */
	st.a [a4]8, a11     /* resume PC after `call setjmp` */
	st.a [a4]12, a12
	st.a [a4]16, a13
	st.a [a4]20, a14
	st.a [a4]24, a15
	st.w [a4]28, d8
	st.w [a4]32, d9
	st.w [a4]36, d10
	st.w [a4]40, d11
	st.w [a4]44, d12
	st.w [a4]48, d13
	st.w [a4]52, d14
	st.w [a4]56, d15

	mov d2, 0
	ret

	.section .text.longjmp,"ax",@progbits
	.globl longjmp
	.p2align 1
	.type longjmp,@function
longjmp:
	/* a4 = jmp_buf env, d4 = val (mapped to 1 if 0). */
	mov d0, 0
	mov d1, 1
	ne d2, d4, d0
	sel d4, d2, d4, d1

	/* Load saved caller PCXI (low 20-bit CSA link) into d5 / d6. */
	ld.w d5, [a4]0
	movh d7, 0x0010
	addi d7, d7, -1
	and d6, d5, d7

	/* Disable interrupts while manipulating FCX/PCXI/PSW; preserve ICR.IE in a5. */
	disable d3
	mov.a a5, d3

	/* Unwind CSA frames from current PCXI back onto FCX until match. */
	mfcr d0, 0xFE00
.Llj_loop:
	and d1, d0, d7
	jeq d1, d6, .Llj_done
	mov d2, 0
	jeq d1, d2, .Llj_done
	movh d2, 0x000F
	and d2, d0, d2
	mov d3, 12
	sh d2, d2, d3
	movh d3, 0x0001
	addi d3, d3, -1
	and d3, d0, d3
	mov d0, 6
	sh d3, d3, d0
	or d2, d2, d3
	mov.a a2, d2
	ld.w d0, [a2]0
	mfcr d2, 0xFE38
	st.w [a2]0, d2
	mtcr 0xFE38, d1
	j .Llj_loop
.Llj_done:
	ld.w d0, [a4]60
	mtcr 0xFE04, d0     /* restore exact caller PSW (incl. CDC) */
	mtcr 0xFE00, d5     /* restore exact caller PCXI */
	isync

	ld.a a3, [a4]8      /* resume PC into scratch a3 */
	ld.a a10, [a4]4     /* caller SP */
	ld.a a11, [a4]64    /* caller's own outer return addr */
	ld.a a12, [a4]12
	ld.a a13, [a4]16
	ld.a a14, [a4]20
	ld.a a15, [a4]24
	ld.w d8, [a4]28
	ld.w d9, [a4]32
	ld.w d10, [a4]36
	ld.w d11, [a4]40
	ld.w d12, [a4]44
	ld.w d13, [a4]48
	ld.w d14, [a4]52
	ld.w d15, [a4]56

	mov d2, d4
	mov.d d3, a5
	restore d3
	ji a3
