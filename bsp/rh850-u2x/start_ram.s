	.include "bsp/common/rh850_vectors.inc"
	.include "bsp/common/rh850_startup.inc"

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

	/* Enable FPU (PSW.CU0 = bit 16) and FXU (PSW.CU1 = bit 17). */
	stsr 5, r6, 0
	mov 0x00030000, r7
	or r7, r6
	ldsr r6, 5, 0
	syncp

	/* Set RAM vector base EBASE to _reset_vector (Cluster RAM). */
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
	mov __EIINT_TABLE, r6
	ldsr r6, 4, 1		/* INTBP */
	synci

	/* Zero-initialize .bss and .sbss only (preserve .hil_mailbox and .data). */
	mov __BSS_BEGIN, r7
	mov __BSS_END, r8
.Lbss_loop:
	cmp r8, r7
	bnl .Lbss_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lbss_loop
.Lbss_done:

	/* Zero-initialize .shared_bss in Cluster RAM (e.g. rustauto-atomic64 LOCKS). */
	mov __SHARED_BSS_BEGIN, r7
	mov __SHARED_BSS_END, r8
.Lshared_bss_loop:
	cmp r8, r7
	bnl .Lshared_bss_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lshared_bss_loop
.Lshared_bss_done:

	/* Zero-initialize AUTOSAR MPU partition BSS sections in Cluster RAM. */
	rh850_zero_autosar_bss

	rh850_init_base_regs

	rh850_run_init_array

.ifdef RH850_CCRH
	jarl _rust_main, r31
.else
	jarl rust_main, r31
.endif
	.globl _halt
.ifdef RH850_CCRH
	.globl __halt
__halt:
.endif
_halt:
	halt
	jr _halt
	.size _start, . - _start
