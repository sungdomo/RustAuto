/* Resident RAM-loader PE0 startup & context-preserving trampoline for
 * Renesas RH850/U2B24-E (G4MH).
 */

	.section .vectortable,"ax",@progbits
	.globl _reset_vector
	.p2align 9
_reset_vector:
	jr _start			/* 0x000 RESET */
	.p2align 4
	jr _loader_trap			/* 0x010 SYSERR */
	.p2align 4
	jr _loader_trap			/* 0x020 HVTRAP */
	.p2align 4
	jr _loader_trap			/* 0x030 FETRAP */
	.p2align 4
	jr _loader_trap			/* 0x040 TRAP0 */
	.p2align 4
	jr _loader_trap			/* 0x050 TRAP1 */
	.p2align 4
	jr _loader_trap			/* 0x060 RIE */
	.p2align 4
	jr _loader_trap			/* 0x070 FPE/FXE */
	.p2align 4
	jr _loader_trap			/* 0x080 UCPOP */
	.p2align 4
	jr _loader_trap			/* 0x090 MIP/MDP */
	.p2align 4
	jr _loader_trap			/* 0x0A0 PIE */
	.p2align 4
	jr _loader_trap			/* 0x0B0 RFU */
	.p2align 4
	jr _loader_trap			/* 0x0C0 MAE */
	.p2align 4
	jr _loader_trap			/* 0x0D0 RFU */
	.p2align 4
	jr _loader_trap			/* 0x0E0 FENMI */
	.p2align 4
	jr _loader_trap			/* 0x0F0 FEINT */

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

	/* Set Flash vector base EBASE to _reset_vector. */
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
	synci

	/* Copy .data from Flash LMA to LOADER_RAM. */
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

	/* Zero-initialize .bss in LOADER_RAM. */
	mov __BSS_BEGIN, r7
	mov __BSS_END, r8
.Lbss_loop:
	cmp r8, r7
	bnl .Lbss_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lbss_loop
.Lbss_done:

	/* Set stack pointer (r3) and SDA global pointer (r4/gp). */
	mov __STACK_BEGIN, r3
	mov __gp, r4

	jarl rust_main, r31
.Lhang:
	halt
	jr .Lhang
	.size _start, . - _start

/* Trap handler: if a RAM target is active, capture EIPC/EIIC/FEPC/FEIC and
 * unwind directly back to _u2b24e_loader_return.
 */
	.section .text._loader_trap,"ax",@progbits
	.globl _loader_trap
	.p2align 2
_loader_trap:
	mov LOADER_ACTIVE, r1
	ld.w 0[r1], r10
	cmp r0, r10
	be .Ltrap_halt

	mov LOADER_TRAP_INFO, r1
	st.w r0, 0[r1]
	mov 1, r10
	st.w r10, 0[r1]		/* flag = 1 */
	stsr 0, r10, 0		/* EIPC */
	st.w r10, 4[r1]
	stsr 13, r10, 0		/* EIIC */
	st.w r10, 8[r1]
	stsr 2, r10, 0		/* FEPC */
	st.w r10, 12[r1]
	stsr 14, r10, 0		/* FEIC */
	st.w r10, 16[r1]
	jr _u2b24e_loader_return
.Ltrap_halt:
	halt
	jr .Ltrap_halt

/* void u2b24e_invoke_ram_target(uint32_t entry)
 * Saves loader callee-saved registers, SP, GP, EBASE, INTBP into
 * LOADER_SAVED_CTX, marks LOADER_ACTIVE = 1, flushes caches/pipeline, and
 * jumps to entry.
 */
	.section .text.u2b24e_invoke_ram_target,"ax",@progbits
	.globl u2b24e_invoke_ram_target
	.p2align 2
	.type u2b24e_invoke_ram_target,@function
u2b24e_invoke_ram_target:
	mov LOADER_SAVED_CTX, r1
	st.w r3, 0[r1]
	st.w r4, 4[r1]
	st.w r20, 8[r1]
	st.w r21, 12[r1]
	st.w r22, 16[r1]
	st.w r23, 20[r1]
	st.w r24, 24[r1]
	st.w r25, 28[r1]
	st.w r26, 32[r1]
	st.w r27, 36[r1]
	st.w r28, 40[r1]
	st.w r29, 44[r1]
	st.w r31, 48[r1]
	stsr 3, r10, 1		/* EBASE */
	st.w r10, 52[r1]
	stsr 4, r10, 1		/* INTBP */
	st.w r10, 56[r1]
	st.w r30, 60[r1]
	stsr 5, r10, 0		/* PSW */
	st.w r10, 64[r1]

	mov LOADER_TRAP_INFO, r1
	st.w r0, 0[r1]
	mov LOADER_ACTIVE, r1
	mov 1, r10
	st.w r10, 0[r1]

	syncm
	synci
	jmp [r6]
	.size u2b24e_invoke_ram_target, . - u2b24e_invoke_ram_target

/* Target _halt trampoline destination: restores loader context and returns to
 * caller of u2b24e_invoke_ram_target.
 */
	.section .text._u2b24e_loader_return,"ax",@progbits
	.globl _u2b24e_loader_return
	.p2align 2
	.type _u2b24e_loader_return,@function
_u2b24e_loader_return:
	di
	mov LOADER_ACTIVE, r1
	st.w r0, 0[r1]

	mov LOADER_SAVED_CTX, r1
	ld.w 0[r1], r3
	ld.w 4[r1], r4
	ld.w 8[r1], r20
	ld.w 12[r1], r21
	ld.w 16[r1], r22
	ld.w 20[r1], r23
	ld.w 24[r1], r24
	ld.w 28[r1], r25
	ld.w 32[r1], r26
	ld.w 36[r1], r27
	ld.w 40[r1], r28
	ld.w 44[r1], r29
	ld.w 48[r1], r31
	ld.w 52[r1], r10
	ldsr r10, 3, 1		/* EBASE */
	ld.w 56[r1], r10
	ldsr r10, 4, 1		/* INTBP */
	ld.w 60[r1], r30
	ld.w 64[r1], r10	/* saved PSW */
	mov 0xFFFFFF3F, r11	/* clear PSW.EP (bit 6) and PSW.NP (bit 7) */
	and r11, r10
	ori 0x20, r10, r10	/* keep PSW.ID (bit 5) set */
	ldsr r10, 5, 0
	syncp
	synci
	jmp [r31]
	.size _u2b24e_loader_return, . - _u2b24e_loader_return

	.section .bss,"aw",@nobits
	.p2align 2
	.globl LOADER_SAVED_CTX
LOADER_SAVED_CTX:
	.space 68
	.globl LOADER_ACTIVE
LOADER_ACTIVE:
	.space 4
	.globl LOADER_TRAP_INFO
LOADER_TRAP_INFO:
	.space 20
