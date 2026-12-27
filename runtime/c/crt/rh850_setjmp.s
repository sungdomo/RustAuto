	.section .text.setjmp,"ax",@progbits
.ifdef RH850_CCRH
	.globl _setjmp
	.p2align 2
	.type _setjmp,@function
_setjmp:
.else
	.globl setjmp
	.p2align 2
	.type setjmp,@function
setjmp:
.endif
	/* r6 = jmp_buf env; save callee-saved GPRs r3, r20..r29, r31. */
	st.w r3, 0[r6]
	st.w r20, 4[r6]
	st.w r21, 8[r6]
	st.w r22, 12[r6]
	st.w r23, 16[r6]
	st.w r24, 20[r6]
	st.w r25, 24[r6]
	st.w r26, 28[r6]
	st.w r27, 32[r6]
	st.w r28, 36[r6]
	st.w r29, 40[r6]
	st.w r31, 44[r6]
	mov r0, r10
	jmp [r31]
.ifdef RH850_CCRH
	.size _setjmp, . - _setjmp
.else
	.size setjmp, . - setjmp
.endif

	.section .text.longjmp,"ax",@progbits
.ifdef RH850_CCRH
	.globl _longjmp
	.p2align 2
	.type _longjmp,@function
_longjmp:
.else
	.globl longjmp
	.p2align 2
	.type longjmp,@function
longjmp:
.endif
	/* r6 = jmp_buf env, r7 = val (mapped to 1 if 0). */
	mov r7, r10
	cmp r0, r10
	bne .Lrh_lj_nz
	mov 1, r10
.Lrh_lj_nz:
	ld.w 0[r6], r3
	ld.w 4[r6], r20
	ld.w 8[r6], r21
	ld.w 12[r6], r22
	ld.w 16[r6], r23
	ld.w 20[r6], r24
	ld.w 24[r6], r25
	ld.w 28[r6], r26
	ld.w 32[r6], r27
	ld.w 36[r6], r28
	ld.w 40[r6], r29
	ld.w 44[r6], r31
	jmp [r31]
.ifdef RH850_CCRH
	.size _longjmp, . - _longjmp
.else
	.size longjmp, . - longjmp
.endif
