	.text
	.globl rh850_phase5_test
	.p2align 2
rh850_phase5_test:
	/* P0 fixes: MUL, SETF (32-bit), SYNCM/SYNCP (16-bit), CLL, JARL [r], LD.BU/HU */
	mul r6, r7, r0
	mulu r6, r7, r8
	cmp r6, r7
	setf lt, r10
	setf ge, r11
	setf c, r12
	setf nc, r13
	syncm
	syncp
	synci
	synce
	cll
	jarl [r6], r31
	ld.bu 0[r6], r7
	ld.bu 1[r6], r8
	ld.hu 2[r6], r9

	/* Short 16-bit Bcond (Format III) */
	be .Lshort_target
	bne .Lshort_target
	blt .Lshort_target
	bge .Lshort_target
	bl .Lshort_target
	bnl .Lshort_target
	nop
.Lshort_target:
	nop

	/* Long 32-bit Bcond disp17 relaxation across >300 byte gap */
	be .Lfar_target
	bne .Lfar_target
	blt .Lfar_target
	bge .Lfar_target
	bl .Lfar_target
	bnl .Lfar_target
	.space 320
.Lfar_target:
	nop

	/* G4MH system, privileged, cache, and virtualization (+hv) instructions */
	ldsr r6, 5, 0
	stsr 5, r6, 0
	fetrap 1
	syscall 2
	rie
	halt
	snooze
	cache 0, [r6]
	pref 0, [r6]
	pushsp r20-r29
	popsp r20-r29
	resbank
	ldm.mp [r6], 0-3
	stm.mp 0-3, [r6]
	hvtrap 1
	ldm.gsr [r6]
	stm.gsr [r6]
	feret
	.globl rh850_phase5_far_call
	jr rh850_phase5_far_call
	.space 64
rh850_phase5_far_call:
	jarl rh850_phase5_test, r31
	jmp [r31]
