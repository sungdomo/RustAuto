	.section .text._Unwind_RaiseException,"ax",@progbits
.ifdef RH850_CCRH
	.globl __Unwind_RaiseException
	.p2align 2
	.type __Unwind_RaiseException,@function
__Unwind_RaiseException:
.else
	.globl _Unwind_RaiseException
	.p2align 2
	.type _Unwind_RaiseException,@function
_Unwind_RaiseException:
.endif
	mov 0, r8
	jr .Lrh_unwind_common

.ifdef RH850_CCRH
	.globl __Unwind_Resume
	.p2align 2
	.type __Unwind_Resume,@function
__Unwind_Resume:
.else
	.globl _Unwind_Resume
	.p2align 2
	.type _Unwind_Resume,@function
_Unwind_Resume:
.endif
	mov 1, r8

.Lrh_unwind_common:
	/* r6 = UnwindException *, r8 = is_resume (0=Raise, 1=Resume).
	 * Allocate RH850UnwindRegs (gpr[32], pc, exc_ptr, selector) = 140 bytes (align 144). */
	addi -144, r3, r3
	addi 144, r3, r1
	st.w r1, 12[r3]     /* entry caller SP (r3) */
	st.w r20, 80[r3]
	st.w r21, 84[r3]
	st.w r22, 88[r3]
	st.w r23, 92[r3]
	st.w r24, 96[r3]
	st.w r25, 100[r3]
	st.w r26, 104[r3]
	st.w r27, 108[r3]
	st.w r28, 112[r3]
	st.w r29, 116[r3]
	st.w r30, 120[r3]
	st.w r31, 124[r3]
	st.w r31, 128[r3]   /* initial pc = return address */

	mov r3, r7          /* &regs */
.ifdef RH850_CCRH
	jarl __rustauto_rh850_unwind, r31
.else
	jarl _rustauto_rh850_unwind, r31
.endif
	cmp r0, r10
	be .Lrh_install
	ld.w 124[r3], r31
	addi 144, r3, r3
	jmp [r31]

.Lrh_install:
	/* Restore landing frame registers and jump to landing pad. */
	ld.w 132[r3], r6    /* exc_ptr */
	ld.w 136[r3], r7    /* selector */
	ld.w 80[r3], r20
	ld.w 84[r3], r21
	ld.w 88[r3], r22
	ld.w 92[r3], r23
	ld.w 96[r3], r24
	ld.w 100[r3], r25
	ld.w 104[r3], r26
	ld.w 108[r3], r27
	ld.w 112[r3], r28
	ld.w 116[r3], r29
	ld.w 120[r3], r30
	ld.w 124[r3], r31
	ld.w 128[r3], r1    /* landing_pad */
	ld.w 12[r3], r3     /* restore landing frame SP last */
	jmp [r1]
