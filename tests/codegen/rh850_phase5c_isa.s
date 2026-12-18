	.text
	.globl rh850_phase5c_test
	.p2align 2
rh850_phase5c_test:
	/* Branchless select & conditional arithmetic */
	cmp r6, r7
	cmov z, r8, r9, r10
	cmov nz, -5, r9, r11
	add r6, r7
	adf c, r8, r9, r12
	sub r6, r7
	sbf c, r8, r9, r13

	/* Bit / byte / extend / rotate / bitfield */
	bsw r6, r7
	bsh r6, r8
	hsw r6, r9
	hsh r6, r10
	sch0r r6, r11
	sch1r r6, r12
	sch0l r6, r13
	sch1l r6, r14
	rotl 5, r6, r15
	rotl r7, r6, r16
	sxb r6
	sxh r7
	zxb r8
	zxh r9
	bins r6, 4, 8, r10
	bins r6, 12, 8, r11
	bins r6, 20, 6, r12

	/* Compact ALU / immediate / saturating / WCET div */
	cmp 7, r6
	tst r6, r7
	not r6, r8
	subr r6, r9
	shl 3, r6
	shr 4, r7
	sar 2, r8
	shl r6, r7, r10
	shr r6, r7, r11
	sar r6, r7, r12
	andi 0x00FF, r6, r13
	ori 0x1234, r6, r14
	xori 0x55AA, r6, r15
	movhi 0x1234, r0, r16
	movea -16, r16, r17
	satadd r6, r7
	satadd -4, r8
	satadd r6, r7, r18
	satsub r6, r7
	satsub r6, r7, r19
	div r6, r7, r8
	divu r6, r9, r10

	/* Sub-word G4MH LL/SC atomics & double-word memory */
	ldl.bu [r6], r7
	stc.b r7, [r6]
	ldl.hu [r6], r8
	stc.h r8, [r6]
	ld.dw 16[r6], r12
	st.dw r12, 24[r6]

	/* Extra single-precision FPU */
	minf.s r6, r7, r8
	maxf.s r6, r7, r9
	fmsf.s r6, r7, r10
	fnmaf.s r6, r7, r11
	fnmsf.s r6, r7, r12
	cmpf.s eq, r6, r7, 0
	cmovf.s 0, r8, r9, r10
	trfsr

	/* Double-precision hardware FPU (even GPR pairs) */
	addf.d r6, r8, r10
	subf.d r6, r8, r12
	mulf.d r6, r8, r14
	divf.d r6, r8, r16
	minf.d r6, r8, r18
	maxf.d r6, r8, r20
	sqrtf.d r6, r8
	absf.d r8, r10
	negf.d r10, r12
	cmpf.d olt, r6, r8, 0
	cmovf.d 0, r10, r12, r14
	cvtf.sd r6, r8
	cvtf.ds r8, r6
	cvtf.wd r6, r10
	cvtf.uwd r7, r12
	trncf.dw r10, r6
	trncf.duw r12, r7
	cvtf.ld r10, r12
	cvtf.uld r12, r14
	trncf.dl r14, r16
	trncf.dul r16, r18
	jmp [r31]
