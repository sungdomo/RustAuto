	.section .text._Unwind_RaiseException,"ax",@progbits
	.globl _Unwind_RaiseException
	.p2align 1
	.type _Unwind_RaiseException,@function
_Unwind_RaiseException:
	mov d6, 0
	j .Ltc_unwind_common

	.globl _Unwind_Resume
	.p2align 1
	.type _Unwind_Resume,@function
_Unwind_Resume:
	mov d6, 1

.Ltc_unwind_common:
	/* a4 = UnwindException *, d6 = is_resume (0=Raise, 1=Resume).
	 * On entry, PCXI points to our own call's CSA (holding caller's upper ctx). */
	mfcr d4, 0xFE00     /* cur_pcxi */
	mov.d d5, a11       /* cur_a11 (return PC in caller) */
	lea a10, [a10]-16   /* TcLandingPlan { target_csa_link, landing_pad, exc_ptr, selector } */
	mov.aa a5, a10
	call _rustauto_tc_unwind
	mov d3, 0
	jeq d2, d3, .Ltc_install
	lea a10, [a10]16
	ret

.Ltc_install:
	/* Load landing plan into scratch registers before touching PCXI/A10. */
	ld.w d8, [a10]0     /* target_csa_link */
	ld.w d9, [a10]4     /* landing_pad */
	ld.w d10, [a10]8    /* exc_ptr */
	ld.w d11, [a10]12   /* selector */

	/* Disable interrupts while manipulating FCX/PCXI/PSW; preserve ICR.IE in a4. */
	disable d3
	mov.a a4, d3

	/* Free CSAs onto FCX until reaching target_csa_link. */
	movh d7, 0x0010
	addi d7, d7, -1
	and d6, d8, d7      /* target 20-bit link */
	mfcr d0, 0xFE00     /* cur PCXI */
.Ltc_free_loop:
	and d1, d0, d7
	jeq d1, d6, .Ltc_at_target
	mov d2, 0
	jeq d1, d2, .Ltc_abort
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
	ld.w d0, [a2]0      /* next PCXI */
	mfcr d2, 0xFE38     /* old FCX */
	st.w [a2]0, d2
	mtcr 0xFE38, d1     /* push freed CSA onto FCX */
	j .Ltc_free_loop

.Ltc_at_target:
	/* Compute address of target_csa in a2; copy plan fields to safe lower regs. */
	movh d2, 0x000F
	and d2, d6, d2
	mov d3, 12
	sh d2, d2, d3
	movh d3, 0x0001
	addi d3, d3, -1
	and d3, d6, d3
	mov d0, 6
	sh d3, d3, d0
	or d2, d2, d3
	mov.a a2, d2

	mov.a a3, d9        /* landing_pad */
	mov d4, d10         /* exc_ptr -> D4 */
	mov d5, d11         /* selector -> D5 */

	/* Restore landing frame's upper context saved inside target_csa. */
	ld.w d0, [a2]0      /* outer PCXI */
	ld.w d1, [a2]4      /* outer PSW */
	ld.a a10, [a2]8     /* landing frame SP */
	ld.a a11, [a2]12    /* landing frame RA */
	ld.w d8, [a2]16
	ld.w d9, [a2]20
	ld.w d10, [a2]24
	ld.w d11, [a2]28
	ld.a a12, [a2]32
	ld.a a13, [a2]36
	ld.a a14, [a2]40
	ld.a a15, [a2]44
	ld.w d12, [a2]48
	ld.w d13, [a2]52
	ld.w d14, [a2]56
	ld.w d15, [a2]60

	/* Return target_csa itself to FCX, restore PSW & PCXI, and jump to landing pad. */
	mfcr d2, 0xFE38
	st.w [a2]0, d2
	mtcr 0xFE38, d6
	mtcr 0xFE04, d1
	mtcr 0xFE00, d0
	isync
	mov.d d3, a4
	restore d3
	ji a3

.Ltc_abort:
	mov.d d3, a4
	restore d3
	call abort
