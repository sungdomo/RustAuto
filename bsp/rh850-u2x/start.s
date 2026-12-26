	.include "bsp/common/rh850_vectors.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	/* Lockstep-safe GPR initialization (U2B HW UM Table 3.259). */
	mov r0, r1
	mov r0, r2
	mov r0, r3
	mov r0, r4
	mov r0, r5
	mov r0, r6
	mov r0, r7
	mov r0, r8
	mov r0, r9
	mov r0, r10
	mov r0, r11
	mov r0, r12
	mov r0, r13
	mov r0, r14
	mov r0, r15
	mov r0, r16
	mov r0, r17
	mov r0, r18
	mov r0, r19
	mov r0, r20
	mov r0, r21
	mov r0, r22
	mov r0, r23
	mov r0, r24
	mov r0, r25
	mov r0, r26
	mov r0, r27
	mov r0, r28
	mov r0, r29
	mov r0, r30
	mov r0, r31

	/* Enable FPU coprocessor 0 (PSW.CU0 = bit 16) before FPU SR init. */
	stsr 5, r6, 0
	mov 0x00010000, r7
	or r7, r6
	ldsr r6, 5, 0
	syncp

	/* Lockstep-safe basic and FPU system register initialization. */
	ldsr r0, 0, 0		/* EIPC */
	ldsr r0, 2, 0		/* FEPC */
	ldsr r0, 6, 0		/* FPSR */
	ldsr r0, 7, 0		/* FPEPC */
	ldsr r0, 8, 0		/* FPST */
	ldsr r0, 9, 0		/* FPCC */
	ldsr r0, 16, 0		/* CTPC */
	ldsr r0, 28, 0		/* EIWR */
	ldsr r0, 29, 0		/* FEWR */
	mov _reset_vector, r6
	ldsr r6, 3, 1		/* EBASE */
	ldsr r0, 4, 1		/* INTBP */
	ldsr r0, 6, 2		/* MEA */
	ldsr r0, 8, 2		/* MEI */
	ldsr r0, 18, 2		/* RBIP */
	synci

	/* Zero-initialize Local RAM for ECC consistency (covers .bss and .stack). */
	mov __LRAM_BEGIN, r7
	mov __LRAM_END, r8
.Lecc_loop:
	cmp r8, r7
	bnl .Lecc_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lecc_loop
.Lecc_done:

	/* Set stack pointer and Small Data Area global pointer after Local RAM ECC init. */
	mov __STACK_BEGIN, r3
	mov __gp, r4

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

.ifdef RH850_CCRH
	jarl _rust_main, r31
.else
	jarl rust_main, r31
.endif
	.globl _halt
_halt:
	halt
	jr _halt
	.size _start, . - _start
