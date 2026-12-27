/* Shared Renesas RH850 (G3M / G4MH) bare-metal startup primitives.
 *
 * Included by:
 *   - runtime/c/crt/rh850_crt0.s
 *   - bsp/rh850-u2x/start.s
 *   - bsp/rh850-u2x/start_ram.s
 */

.macro rh850_init_gprs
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
.endm

.macro rh850_init_sysregs psw_cu_mask=0x00010000, init_bank2=1
	/* Enable coprocessors in PSW (CU0 = bit 16, CU1 = bit 17) before FPU SR init. */
	stsr 5, r6, 0
	mov \psw_cu_mask, r7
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
.if \init_bank2
	ldsr r0, 6, 2		/* MEA */
	ldsr r0, 8, 2		/* MEI */
	ldsr r0, 18, 2		/* RBIP */
.endif
	synci
.endm

.macro rh850_zero_words begin_sym, end_sym
	/* Zero-initialize 32-bit word range [begin_sym, end_sym). */
	mov \begin_sym, r7
	mov \end_sym, r8
.Lzero_loop_\@:
	cmp r8, r7
	bnl .Lzero_done_\@
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lzero_loop_\@
.Lzero_done_\@:
.endm

.macro rh850_copy_words lma_sym, begin_sym, end_sym
	/* Copy 32-bit words from lma_sym to [begin_sym, end_sym). */
	mov \lma_sym, r6
	mov \begin_sym, r7
	mov \end_sym, r8
.Lcopy_loop_\@:
	cmp r8, r7
	bnl .Lcopy_done_\@
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Lcopy_loop_\@
.Lcopy_done_\@:
.endm
